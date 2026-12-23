use anyhow::Result;
use eframe::egui;
use log::info;
use std::sync::Arc;
use std::sync::Mutex;

// Domain modules
mod hardware;
mod processing;
mod system;
mod session;
mod ui;

use crate::processing::PixelSorter;
use crate::ui::PixelSorterApp;
use crate::hardware::{CameraController, UpsConfig};

fn main() -> Result<()> {
    // Set up logging (Info level for production)
    env_logger::Builder::from_default_env()
        .filter_level(log::LevelFilter::Info)
        .init();
    
    info!("Starting Raspberry Pi Pixel Sorter (Rust Edition)");

    // Load UPS configuration
    let ups_config = load_ups_config();
    
    // Start UPS monitoring (runs in background)
    hardware::start_monitoring(ups_config);
    
    // Initialize components
    let pixel_sorter = Arc::new(PixelSorter::new());

    // Initialize Camera controller  
    let camera_controller = match CameraController::new() {
        Ok(controller) => {
            Some(Arc::new(Mutex::new(controller)))
        }
        Err(e) => {
            log::error!("Camera initialization failed: {}. Camera features disabled.", e);
            None
        }
    };

    // Load application icon
    let icon_data = load_icon();
    
    // KIOSK MODE: Fullscreen borderless window (press ESC to exit for debugging)
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1920.0, 1080.0])    // Force full resolution
            .with_fullscreen(true)                // Start in fullscreen
            .with_maximized(true)                 // Maximize if fullscreen fails
            .with_decorations(false)              // No title bar or borders
            .with_resizable(false)                // Cannot be resized
            .with_icon(icon_data),                // Set window icon
        ..Default::default()
    };

    info!("Launching GUI application...");

    // Run the application
    eframe::run_native(
        "Raspberry Pi Pixel Sorter",
        options,
        Box::new(|cc| {
            // Setup egui style for touch interface
            setup_touch_style(&cc.egui_ctx);
            crate::ui::background::start_heartbeat(&cc.egui_ctx, std::time::Duration::from_secs(2));
            
            Box::new(PixelSorterApp::new(
                pixel_sorter,
                camera_controller,
            ))
        }),
    )
    .map_err(|e| anyhow::anyhow!("Failed to run application: {}", e))?;

    info!("Application shut down gracefully");
    Ok(())
}

fn setup_touch_style(ctx: &egui::Context) {
    // Force 1.0 zoom to use full resolution (disable DPI scaling)
    ctx.set_zoom_factor(1.0);
    crate::ui::theme::install_fonts(ctx);
    
    let mut style = (*ctx.style()).clone();
    
    // Kiosk-style UI with minimal margins
    style.spacing.button_padding = egui::vec2(16.0, 12.0);
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.window_margin = egui::Margin::same(4.0);  // Minimal margins
    style.spacing.menu_margin = egui::Margin::same(4.0);
    
    // Larger text for better readability
    style.text_styles.insert(
        egui::TextStyle::Button,
        egui::FontId::new(18.0, egui::FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Body,
        egui::FontId::new(16.0, egui::FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Heading,
        egui::FontId::new(24.0, egui::FontFamily::Proportional),
    );
    
    // Touch-friendly slider and other controls
    style.spacing.slider_width = 300.0;
    style.spacing.combo_width = 200.0;
    
    ctx.set_style(style);
}

fn load_icon() -> egui::IconData {
    // Try to load icon from file, fallback to embedded default
    match crate::ui::helpers::load_logo_image() {
        Some(rgba) => {
            let (width, height) = rgba.dimensions();
            egui::IconData {
                rgba: rgba.into_raw(),
                width,
                height,
            }
        }
        None => {
            // Fallback: Create a simple colored square as default icon
            let width = 64;
            let height = 64;
            let mut rgba = vec![0u8; (width * height * 4) as usize];
            
            // Create a simple gradient icon
            for y in 0..height {
                for x in 0..width {
                    let idx = ((y * width + x) * 4) as usize;
                    rgba[idx] = (x * 255 / width) as u8;      // R
                    rgba[idx + 1] = (y * 255 / height) as u8; // G
                    rgba[idx + 2] = 150;                       // B
                    rgba[idx + 3] = 255;                       // A
                }
            }
            
            egui::IconData {
                rgba,
                width,
                height,
            }
        }
    }
}

fn load_ups_config() -> UpsConfig {
    use std::fs;
    
    let config_path = crate::system::paths::ups_config_path();
    
    // Try to load from file
    if let Ok(contents) = fs::read_to_string(&config_path) {
        let config = UpsConfig::parse(&contents);
        info!("UPS configuration loaded from {}", config_path.display());
        config
    } else {
        info!("No UPS config found at {}, using defaults (disabled)", config_path.display());
        UpsConfig::default()
    }
}