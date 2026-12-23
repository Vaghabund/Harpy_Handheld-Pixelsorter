# Changelog

Notable changes to Harpy. The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

### December 2026

#### Added
- STL files for the enclosure and display stand, with nut pockets, print pause heights and screws documented
- Renders of the device in the README

#### Changed
- README rewritten as technical documentation
- The default battery address is `0x42` (INA219), and the config template no longer lists a setting the app ignores

#### Removed
- Outdated battery guides in `docs/`

#### Fixed
- Opening the gallery no longer drops an unsaved edit: closing it returns to the edit, and opening another image asks first
- A failed save is no longer reported as saved
- Saving while a sort is running stores the new result instead of the previous one
- "Delete after copying" waits until the images are written to the USB drive, and keeps edits saved during the export
- Comments after a value in `ups_config.toml`, as shown in the README, no longer reset that value to its default
- An update whose build failed or was interrupted is offered again instead of showing as up to date
- Cropping keeps the hue tint
- The export screen no longer writes a test file to the USB drive on every frame; a drive is tested once when it appears
- The export screen lists every session, so all of them can be selected or deselected
- Images larger than the graphics chip supports are scaled down instead of crashing the app
- A crash in a background task shows a message instead of closing the app
- The camera preview restarts by itself if the camera process stops
- Sleep mode saves power: the camera stops and the screen is no longer redrawn constantly
- Sleep mode, USB detection and the low-battery exit also work while an image is open and nobody touches the screen
- Long lists in the gallery and USB browser scroll when dragged by a row or image
- Build on Windows
- CI with current clippy versions

### October 2026

#### Added
- Gesture-driven UI: drag on the image to set threshold or hue, edge panels for all actions, full-screen sheets
- In-app gallery with viewer, editing and deleting
- USB image browser, and export of selected sessions
- Kiosk without a desktop: Raspberry Pi OS Lite with cage, plus automatic mounting of USB sticks
- Halftone harpy logo and animated splash screen
- Prompt to save before a new photo replaces an unsaved edit
- `HARPY_APP_DIR` and `HARPY_USB_DIR` environment variables
- CI with clippy and tests

#### Changed
- Sorting runs in parallel and off the UI thread, as do capture, export and update checks
- Black and White modes sort by luminance instead of the red channel
- Saving resets the hue, so the tint no longer stacks with every pass
- "Exit App" is replaced by "Power off"
- Default low-battery threshold is 6.4 V for the whole pack

#### Removed
- GTK file dialog, `tokio`, `lazy_static` and the X11 desktop setup

#### Fixed
- Low-battery shutdown never triggered, because "Discharging" was read as charging
- Low-battery countdown continued after a charger was connected
- Memory use grew without limit while the camera preview was not visible
- "Pull & restart" was stopped before it could finish
- "Restart app" did not restart the kiosk service
- Failed captures and image loads gave no message

### October to November 2025

#### Added
- Battery monitoring with a safe shutdown for UPS HATs
- Developer menu with update check
- USB export dialog that opens when a drive is plugged in, with optional deletion after copying

#### Changed
- Source split into `hardware`, `processing`, `session`, `system` and `ui`
- Updates are pulled and rebuilt by a background script instead of blocking startup

## [0.1.0] - 2025-10-22

First version.

- Horizontal, vertical and diagonal pixel sorting with threshold and hue controls
- Live camera preview and capture through rpicam
- Crop, and iterative sorting with one folder per session
- USB export
- Fullscreen touch interface with splash screen and sleep mode
