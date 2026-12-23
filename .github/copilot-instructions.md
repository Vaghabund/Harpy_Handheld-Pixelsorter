# Harpy: instructions for coding agents

Kiosk app for a handheld pixel sorter: Raspberry Pi 5, 7" touchscreen, camera. Rust 2021, eframe/egui 0.24. Read [README.md](../README.md) first: it covers hardware, controls, the sorting algorithm, architecture and deployment. This file only lists what matters when changing code.

## Where things go

| Change | Place |
|---|---|
| Sorting algorithm or mode | `src/processing/pixel_sorter.rs` |
| Tint, sort jobs | `src/processing/image_ops.rs` |
| Camera and edit screens, gestures, edge panels | `src/ui/controls.rs` |
| Full-screen dialogs (power, export, developer menu) | `src/ui/sheets.rs` |
| Gallery and USB browser | `src/ui/files.rs` |
| Fonts, colours, shared widgets | `src/ui/theme.rs` |
| App state and main loop | `src/ui/mod.rs`, screens in `src/ui/state.rs` |
| Saving, sessions, USB export | `src/session/` |
| Camera and battery | `src/hardware/` |
| Paths, USB mounts, shutdown, updates | `src/system/` |
| Kiosk service and setup | `deployment/` |

## Rules

- Never block the UI thread. Run slow work as a `BackgroundTask` (`src/ui/background.rs`) and poll it once per frame.
- Design sizes for a 1024 px wide screen and multiply them by `theme::scale(ctx)`.
- Keep touch targets large and do not rely on hover or a visible cursor.
- Resolve files through `src/system/paths.rs`, not the working directory.
- The app runs without a desktop: no file dialogs, no GTK, no X11.
- Guard Linux-only calls with `#[cfg(target_os = "linux")]`, so the app still builds on Windows.
- `matches_reference_implementation` protects the sorting output. Only change it if the output is meant to change.

## Checks

```bash
cargo clippy --all-targets -- -D warnings
cargo test
```

CI runs both. Without a camera the preview shows a test pattern; set `HARPY_USB_DIR` to a folder of images to test editing.

For user-visible changes, update `CHANGELOG.md`, and `README.md` if controls, configuration or setup change.
