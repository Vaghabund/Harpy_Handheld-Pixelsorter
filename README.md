<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/banner-dark.webp">
  <img alt="Harpy handheld pixel sorter, front view" src="docs/images/banner-light.webp">
</picture>

# Harpy

Kiosk app for a handheld pixel sorter: Raspberry Pi 5, 7" touchscreen, camera. Written in Rust with egui, it boots straight into the camera screen without a desktop.

[Hardware](#hardware) · [Install](#install-on-the-pi) · [Controls](#controls) · [Sorting](#how-the-sorting-works) · [Architecture](#architecture) · [Configuration](#configuration) · [Development](#development) · [Troubleshooting](#troubleshooting)

## Hardware

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/parts-dark.webp">
  <img alt="Exploded view: camera cover, case, power supply, Raspberry Pi 5, 7-inch touchscreen, front" src="docs/images/parts-light.webp">
</picture>

| Part | Notes |
|---|---|
| Raspberry Pi 5 | 4 GB or 8 GB |
| 7" HDMI touchscreen | USB touch. The UI is designed at 1024 px width and scales with the screen |
| Raspberry Pi camera | Any module supported by `rpicam-apps` |
| UPS HAT (optional) | 2S Li-ion with an INA219-style voltage monitor, see [Battery](#battery) |
| microSD card | 32 GB or more |
| 3D-printed enclosure | STL files in [`enclosure/`](enclosure), see below |

### Enclosure

| File | Part | Size (mm) |
|---|---|---|
| [`harpy-front.stl`](enclosure/harpy-front.stl) | Front frame around the screen | 223 × 133 × 17.5 |
| [`harpy-case.stl`](enclosure/harpy-case.stl) | Main case | 223 × 133 × 49.5 |
| [`harpy-camera-cover.stl`](enclosure/harpy-camera-cover.stl) | Rear cover with the camera mount | 133 × 66.4 × 25 |
| [`harpy-stand.stl`](enclosure/harpy-stand.stl) | Display stand (optional) | 194.4 × 181.2 × 48 |

Units are millimetres. The parts are not pre-oriented for printing, so set the orientation and supports in your slicer.

**Embedded nuts:** the front and the case have closed pockets for M2 hex nuts. Add a pause to the print at the height below, drop the nuts in, then resume. Pockets are 4.5 mm across flats and 2 mm high; a standard M2 nut is 4 mm wide and 1.6 mm high.

| Part | Nuts | Side on the print bed | Pause at |
|---|---|---|---|
| Front | 4 | Outer face | 10.0 mm |
| Case | 2 | Open side, facing the screen | 32.5 mm |
| Case | 2 | Rear side | 19.0 mm |

**Screws:**

| Joint | Screws |
|---|---|
| Case to front | 4 × M2 × 12 mm |
| Camera cover to case | 2 × M2 × 8 mm |
| Camera module to cover | 4 × M2, hole spacing 21 × 12.5 mm |
| Screen to front | 4 screws to match the threads of your display. Holes are 2.9 mm wide and 6.5 mm deep, with a 4.5 mm recess for the head |

Dimensions, pause heights and screw sizes are measured from the STL files. Socket heads must be 4.5 mm wide or less.

## Install on the Pi

Requires **Raspberry Pi OS Lite (64-bit)**. The app calls `sudo` for shutdown, reboot, service restarts and updates, so its user needs passwordless sudo.

```bash
sudo apt update && sudo apt upgrade -y
sudo apt install -y git build-essential pkg-config rpicam-apps \
    libxkbcommon-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source ~/.cargo/env

git clone https://github.com/Vaghabund/Harpy_Handheld-Pixelsorter.git
cd Harpy_Handheld-Pixelsorter
cargo build --release
bash deployment/setup_autostart.sh
sudo reboot
```

`setup_autostart.sh` adapts to the current user and checkout path. It:

- installs [cage](https://github.com/cage-kiosk/cage), a Wayland compositor that shows a single app
- adds the user to the `video`, `render` and `input` groups
- installs and enables `pixelsort-kiosk.service` on tty1, replacing the login prompt there
- installs a udev rule that mounts USB sticks (FAT32, exFAT, NTFS) under `/media/<user>/<label>`
- sets the default boot target to `multi-user.target` (no desktop)

A login console stays available on tty2 (Ctrl+Alt+F2), and over SSH if you enabled it.

## Controls

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/screens-dark.webp">
  <img alt="Camera screen, sort options panel and threshold dial" src="docs/images/screens-light.webp">
</picture>

| Screen | Gesture | Action |
|---|---|---|
| Camera | Tap the shutter on the right | Take a photo and open it for editing |
| Camera | Tap or swipe in from the left edge | Gallery, Open from USB, Power |
| Edit | Drag left or right on the image | Change the active value (threshold or hue) |
| Edit | Tap or swipe in from the left edge | Direction, sort mode, and which value dragging sets |
| Edit | Tap or swipe in from the right edge | Save, Crop, New photo, Gallery, Export to USB, Power |
| Any | ESC, or 5 taps in the bottom-right corner within 3 s | Developer menu: status, updates, restart, power off |

- **Save** writes the result and loads it as the new source, so passes can be stacked.
- Plugging in a writable USB drive opens the export dialog.
- After 5 minutes without input the app shows a sleep screen; touch to wake.

## How the sorting works

The code is in [`pixel_sorter.rs`](src/processing/pixel_sorter.rs).

1. The image is read as independent lines: rows, columns, or top-left to bottom-right diagonals.
2. Each pixel gets a luminance value: `0.299 R + 0.587 G + 0.114 B` (0–255).
3. A line is split wherever the luminance of two neighbouring pixels differs by more than the **threshold**.
4. Each segment is sorted by luminance. The sort is stable, so equal pixels keep their order.

| Parameter | Range | Effect |
|---|---|---|
| Threshold | 0–125, default 0 | Low values give many short segments, high values give long streaks. At 0 only runs of equal luminance form a segment, so the image stays unchanged |
| Sort mode | Brightness, Black, White | Brightness and Black sort dark to light and are currently identical; White sorts light to dark |
| Hue | 0–360, 0 = off | Tint applied after sorting at 20 % strength, weaker in very dark and very bright areas. Saving bakes it in and resets the value |

Lines are processed in parallel with `rayon`. Sorting runs on a background thread; if a value changes during a sort, only the latest settings are sorted next and the steps in between are skipped.

## Architecture

```
src/
  main.rs        startup, window options, UPS config parsing
  hardware/      camera (rpicam processes), battery monitor
  processing/    sorting, crop, tint, texture upload
  session/       saving, session folders, USB export
  system/        paths, USB mounts, shutdown and restart, git updates
  ui/            app state, screens, gestures, panels, theme
enclosure/       STL files for the 3D-printed case
deployment/      kiosk service, launcher, setup and update scripts, udev rule
```

**Boot:** systemd → `cage` → `start_pixelsort.sh` → `target/release/pixelsort-pi`

**Screens:** `Phase` in [`state.rs`](src/ui/state.rs) is the state machine: `Input` (camera), `Edit`, `Crop`, `Gallery`, `Browse` (USB).

**Camera:** the preview is an MJPEG stream from `rpicam-vid` at 1024×600 and 30 fps, read from stdout and decoded on its own thread. The queue holds two frames and drops new ones when it is full. For a photo the stream stops and `rpicam-still` takes a 1024×600 JPEG.

**Background work:** sorting, capture, file loading, export and update checks each run as a [`BackgroundTask`](src/ui/background.rs), which the UI polls once per frame.

**Look:** fonts, colours and shared widgets are in [`theme.rs`](src/ui/theme.rs), gestures and panels in [`controls.rs`](src/ui/controls.rs).

### Files on disk

```
sorted_images/
  session_YYYYMMDD_HHMMSS/
    edit_001_horizontal.png
    edit_002_vertical.png
```

Exports go to `pixelsort_export/` on the USB drive.

## Configuration

| Variable | Purpose |
|---|---|
| `HARPY_APP_DIR` | Folder for `sorted_images/`, `ups_config.toml` and `deployment/`. Default: the nearest parent folder of the executable that contains `Cargo.toml` |
| `HARPY_USB_DIR` | Treat this folder as the USB drive, for development |

### Battery

Monitoring is off by default. Enable I2C with `sudo raspi-config`, find the address with `sudo i2cdetect -y 1` (package `i2c-tools`), then:

```bash
cp ups_config.toml.template ups_config.toml
```

```toml
[ups]
enabled = true
i2c_bus = 1
i2c_address = 0x42         # your HAT's address
voltage_threshold = 6.4    # volts, whole pack
check_interval_secs = 10
```

The voltage comes from `/sys/class/power_supply` if the HAT provides it there, otherwise from the INA219 bus voltage register over I2C. Below the threshold, and while not charging, a 30-second countdown starts and then the Pi shuts down. It is cancelled if the voltage recovers or a charger is connected.

Current limits:

- The I2C code only understands the INA219 format. Fuel gauges such as the MAX17048 (`0x36`) use a different format and give wrong readings.
- The percentage assumes a 2S pack that is full at 8.4 V.
- Unsaved edits are not saved before a low-battery shutdown.

## Development

The app also builds on Linux and Windows desktops. Without a camera the preview shows an animated test pattern, and photos cannot be taken; open an image through `HARPY_USB_DIR` instead.

```bash
HARPY_USB_DIR=/path/to/images cargo run
```

CI runs these two on every pull request:

```bash
cargo clippy --all-targets -- -D warnings
cargo test
```

Cross-compile for the Pi with [cross](https://github.com/cross-rs/cross), which needs Docker or Podman:

```bash
cargo install cross
cross build --release --target aarch64-unknown-linux-gnu
```

Copy the resulting `pixelsort-pi` to `target/release/` in the checkout on the Pi.

### Updating a device

The app checks `origin/main` 30 seconds after launch. **Pull & restart** in the developer menu runs `update_and_rebuild.sh`, which resets the checkout to `origin/main`, rebuilds it and restarts the service. Local changes to tracked files on the device are lost; `sorted_images/` and `ups_config.toml` are kept. If the build fails, the previous version starts again and the update is offered again.

## Troubleshooting

| Problem | Check |
|---|---|
| App does not start | `systemctl status pixelsort-kiosk.service` and `journalctl -u pixelsort-kiosk.service -n 50` |
| Camera not detected | `rpicam-hello --list-cameras` |
| USB stick not detected | `findmnt` and `journalctl -b \| grep systemd-mount` |
| Wrong resolution or rotation | Append `video=HDMI-A-1:1024x600@60` to the single line in `/boot/firmware/cmdline.txt`, plus `,rotate=180` for an upside-down panel, then reboot |

<details>
<summary>Uninstall the kiosk service</summary>

```bash
sudo systemctl disable --now pixelsort-kiosk.service
sudo rm /etc/systemd/system/pixelsort-kiosk.service /etc/udev/rules.d/99-harpy-usb-automount.rules
sudo systemctl enable getty@tty1.service
sudo systemctl daemon-reload
```

The checkout and your saved images stay where they are.

</details>

## License

MIT, see [LICENSE](LICENSE). The bundled Inter font has [its own license](assets/fonts/Inter-LICENSE.txt).
