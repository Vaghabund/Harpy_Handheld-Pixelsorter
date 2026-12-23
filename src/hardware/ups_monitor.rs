// UPS battery monitor for safe shutdown
// Monitors I2C-based UPS HAT for low battery warnings

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use std::thread::sleep;

// Shared flag to signal shutdown request
static SHUTDOWN_REQUESTED: AtomicBool = AtomicBool::new(false);

// Shared battery status
static BATTERY_STATUS: Mutex<BatteryStatus> = Mutex::new(BatteryStatus {
    voltage: 0.0,
    percentage: 0.0,
    is_charging: false,
    is_available: false,
});

/// Battery status information
#[derive(Clone, Debug)]
pub struct BatteryStatus {
    pub voltage: f32,
    pub percentage: f32,
    pub is_charging: bool,
    pub is_available: bool,
}

impl Default for BatteryStatus {
    fn default() -> Self {
        Self {
            voltage: 0.0,
            percentage: 0.0,
            is_charging: false,
            is_available: false,
        }
    }
}

/// Get current battery status
pub fn get_battery_status() -> BatteryStatus {
    BATTERY_STATUS.lock().unwrap().clone()
}

/// Check if shutdown has been requested by UPS
pub fn is_shutdown_requested() -> bool {
    SHUTDOWN_REQUESTED.load(Ordering::Relaxed)
}

/// UPS Monitor configuration
#[derive(Clone, Debug, PartialEq)]
pub struct UpsConfig {
    pub enabled: bool,
    pub i2c_bus: u8,
    pub i2c_address: u8,
    pub voltage_threshold: f32,  // Minimum voltage before shutdown
    pub check_interval_secs: u64,
}

impl Default for UpsConfig {
    fn default() -> Self {
        Self {
            enabled: false,  // Disabled by default, enable in config
            i2c_bus: 1,      // Usually /dev/i2c-1 on Pi
            i2c_address: 0x42, // Common address for INA219-based UPS HATs
            voltage_threshold: 6.4, // Pack voltage: 2S Li-ion at 3.2V per cell
            check_interval_secs: 10,
        }
    }
}

impl UpsConfig {
    /// Parse the `key = value` lines of ups_config.toml. Missing or invalid
    /// values keep their default; invalid ones are logged.
    pub fn parse(contents: &str) -> Self {
        let mut config = Self::default();
        for line in contents.lines() {
            // No setting contains a '#', so everything after one is a comment
            let line = line.split('#').next().unwrap_or_default();
            let Some((key, value)) = line.split_once('=') else {
                continue; // Blank line, comment or [section]
            };
            let key = key.trim();
            let value = value.trim().trim_matches(['"', '\'']);

            let valid = match key {
                "enabled" => set(&mut config.enabled, value.parse().ok()),
                "i2c_bus" => set(&mut config.i2c_bus, value.parse().ok()),
                "i2c_address" => set(&mut config.i2c_address, parse_address(value)),
                "voltage_threshold" => {
                    set(&mut config.voltage_threshold, value.parse().ok().filter(|v: &f32| v.is_finite()))
                }
                "check_interval_secs" => {
                    set(&mut config.check_interval_secs, value.parse().ok().filter(|&secs| secs > 0))
                }
                _ => {
                    log::warn!("Unknown UPS setting: {}", key);
                    true
                }
            };
            if !valid {
                log::warn!("Invalid UPS setting {} = {:?}, using the default", key, value);
            }
        }
        config
    }
}

/// Store a parsed value; returns false if there is none
fn set<T>(target: &mut T, value: Option<T>) -> bool {
    let valid = value.is_some();
    if let Some(value) = value {
        *target = value;
    }
    valid
}

/// I2C address as hex (0x42) or decimal
fn parse_address(value: &str) -> Option<u8> {
    match value.strip_prefix("0x").or_else(|| value.strip_prefix("0X")) {
        Some(hex) => u8::from_str_radix(hex, 16).ok(),
        None => value.parse().ok(),
    }
}

/// Start UPS monitoring in background
pub fn start_monitoring(config: UpsConfig) {
    if !config.enabled {
        log::info!("UPS monitoring is disabled");
        return;
    }

    std::thread::spawn(move || {
        log::info!("UPS monitoring started (I2C bus {}, address 0x{:02X})", 
                   config.i2c_bus, config.i2c_address);
        
        // Do an immediate check first to populate battery status
        if let Ok((voltage, is_charging)) = check_battery_voltage(&config) {
            let percentage = voltage_to_percentage(voltage, config.voltage_threshold);
            if let Ok(mut status) = BATTERY_STATUS.lock() {
                status.voltage = voltage;
                status.percentage = percentage;
                status.is_charging = is_charging;
                status.is_available = true;
            }
            log::info!("Initial battery status: {:.2}V ({:.0}%) {}", 
                      voltage, percentage, 
                      if is_charging { "charging" } else { "discharging" });
        }
        
        loop {
            sleep(Duration::from_secs(config.check_interval_secs));
            
            // Check battery status
            match check_battery_voltage(&config) {
                Ok((voltage, is_charging)) => {
                    // Calculate percentage (rough estimate based on voltage)
                    let percentage = voltage_to_percentage(voltage, config.voltage_threshold);
                    
                    // Update shared battery status
                    if let Ok(mut status) = BATTERY_STATUS.lock() {
                        status.voltage = voltage;
                        status.percentage = percentage;
                        status.is_charging = is_charging;
                        status.is_available = true;
                    }
                    
                    log::debug!("Battery: {:.2}V ({:.0}%) {}", 
                              voltage, percentage, 
                              if is_charging { "charging" } else { "discharging" });
                    
                    if voltage < config.voltage_threshold && !is_charging {
                        log::warn!("LOW BATTERY WARNING: {:.2}V (threshold: {:.2}V)", 
                                  voltage, config.voltage_threshold);
                        
                        // Give user 30 seconds warning, re-checking so plugging in
                        // a charger (or a transient voltage dip) cancels the shutdown
                        let mut cancelled = false;
                        for i in (1..=6).rev() {
                            log::warn!("Shutting down in {} seconds...", i * 5);
                            sleep(Duration::from_secs(5));
                            if let Ok((voltage, is_charging)) = check_battery_voltage(&config) {
                                if is_charging || voltage >= config.voltage_threshold {
                                    cancelled = true;
                                    break;
                                }
                            }
                        }
                        if cancelled {
                            log::info!("Battery recovered or charger connected - shutdown cancelled");
                            continue;
                        }

                        log::error!("Battery critical! Initiating safe shutdown...");
                        SHUTDOWN_REQUESTED.store(true, Ordering::Relaxed);
                        
                        // Trigger system shutdown
                        if let Err(e) = initiate_system_shutdown() {
                            log::error!("Failed to initiate system shutdown: {}", e);
                        }
                        break;
                    }
                }
                Err(e) => {
                    // Don't spam errors, just log once per minute
                    if config.check_interval_secs <= 60 {
                        log::debug!("Could not read battery voltage: {}", e);
                    }
                }
            }
        }
    });

}

/// Convert voltage to percentage (rough estimation)
fn voltage_to_percentage(voltage: f32, min_voltage: f32) -> f32 {
    // For 2S Li-ion (7.4V nominal):
    // 8.4V = 100%, 6.4V = 0%
    let max_voltage = 8.4;
    
    ((voltage - min_voltage) / (max_voltage - min_voltage) * 100.0).clamp(0.0, 100.0)
}

/// Read battery voltage from I2C UPS HAT
/// Returns (voltage, is_charging)
#[cfg(target_os = "linux")]
fn check_battery_voltage(config: &UpsConfig) -> Result<(f32, bool), String> {
    use std::fs::File;
    use std::io::Read;
    
    let mut is_charging = false;
    
    // Check if charging from sysfs
    let status_paths = [
        "/sys/class/power_supply/battery/status",
        "/sys/class/power_supply/BAT0/status",
    ];
    
    for path in &status_paths {
        if let Ok(mut file) = File::open(path) {
            let mut contents = String::new();
            if file.read_to_string(&mut contents).is_ok() {
                // Exact match: "Discharging" contains "charging" as a substring
                is_charging = contents.trim().eq_ignore_ascii_case("charging");
                break;
            }
        }
    }
    
    // Try to read from sysfs first (some UPS HATs expose this)
    let sysfs_paths = [
        "/sys/class/power_supply/battery/voltage_now",
        "/sys/class/power_supply/BAT0/voltage_now",
        "/sys/class/power_supply/ups/voltage_now",
    ];
    
    for path in &sysfs_paths {
        if let Ok(mut file) = File::open(path) {
            let mut contents = String::new();
            if file.read_to_string(&mut contents).is_ok() {
                if let Ok(microvolts) = contents.trim().parse::<u64>() {
                    let volts = microvolts as f32 / 1_000_000.0;
                    return Ok((volts, is_charging));
                }
            }
        }
    }
    
    // Read directly from I2C using i2cdev
    use i2cdev::core::I2CDevice;
    use i2cdev::linux::LinuxI2CDevice;
    
    let i2c_path = format!("/dev/i2c-{}", config.i2c_bus);
    
    if let Ok(mut dev) = LinuxI2CDevice::new(&i2c_path, config.i2c_address as u16) {
        // INA219-style voltage reading (common for 0x42 UPS HATs)
        // Register 0x02: Bus Voltage Register
        // Read 2 bytes from register 0x02
        if let Ok(buf) = dev.smbus_read_i2c_block_data(0x02, 2) {
            if buf.len() >= 2 {
                // Combine bytes (big-endian)
                let raw_value = ((buf[0] as u16) << 8) | (buf[1] as u16);
                
                // INA219: Voltage = (raw >> 3) * 4mV
                let voltage = ((raw_value >> 3) as f32) * 0.004;
                
                if voltage > 0.0 && voltage < 20.0 {  // Sanity check
                    // Estimate charging based on voltage
                    // 2S Li-ion: > 8.0V usually means charging or full
                    let estimated_charging = voltage > 8.0;
                    return Ok((voltage, is_charging || estimated_charging));
                }
            }
        }
    }
    
    Err("Battery voltage unavailable (sysfs and I2C failed)".to_string())
}

#[cfg(not(target_os = "linux"))]
fn check_battery_voltage(_config: &UpsConfig) -> Result<(f32, bool), String> {
    // On non-Linux (development machines), return safe voltage
    Ok((7.8, false)) // ~75% battery, not charging
}

/// Initiate safe system shutdown
#[cfg(target_os = "linux")]
fn initiate_system_shutdown() -> Result<(), String> {
    use std::process::Command;
    
    log::info!("Executing system shutdown command...");
    
    Command::new("sudo")
        .args(["shutdown", "-h", "now"])
        .spawn()
        .map_err(|e| format!("Failed to execute shutdown: {}", e))?;
    
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn initiate_system_shutdown() -> Result<(), String> {
    log::info!("Shutdown requested (simulated on non-Linux)");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_values_followed_by_comments() {
        // The format shown in the README
        let config = UpsConfig::parse(
            "[ups]\nenabled = true\ni2c_bus = 3\ni2c_address = 0x40         # your HAT's address\n\
             voltage_threshold = 7.0    # volts, whole pack\ncheck_interval_secs = 20 # seconds\n",
        );
        let expected = UpsConfig { enabled: true, i2c_bus: 3, i2c_address: 0x40, voltage_threshold: 7.0, check_interval_secs: 20 };
        assert_eq!(config, expected);
    }

    #[test]
    fn template_matches_the_defaults() {
        assert_eq!(UpsConfig::parse(include_str!("../../ups_config.toml.template")), UpsConfig::default());
    }

    #[test]
    fn invalid_values_keep_their_default() {
        let config = UpsConfig::parse("i2c_address = 0xZZ\nvoltage_threshold = NaN\ncheck_interval_secs = 0\ni2c_bus = \"2\"");
        assert_eq!(config, UpsConfig { i2c_bus: 2, ..UpsConfig::default() });
        assert_eq!(UpsConfig::parse("i2c_address = 65").i2c_address, 0x41);
    }
}
