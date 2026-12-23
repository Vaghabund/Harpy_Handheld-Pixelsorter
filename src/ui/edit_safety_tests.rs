//! The current edit must never be lost without the user choosing to discard it

use super::*;
use crate::session::library::list_sessions;
use image::{Rgb, RgbImage};
use std::path::PathBuf;
use std::time::Duration;

/// App in Edit with a fresh photo, saving to its own temp folder
fn app_with_photo(name: &str) -> (PixelSorterApp, egui::Context) {
    let dir = std::env::temp_dir().join(format!("harpy_edit_{}_{}", name, std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let ctx = egui::Context::default();
    let mut app = PixelSorterApp::new(Arc::new(PixelSorter::new()), None);
    app.images_dir = dir;
    app.capture_task = Some(BackgroundTask::spawn(&ctx, "test-capture", || Ok(photo())));
    wait(&mut app, &ctx, |app| app.capture_task.is_some());
    (app, ctx)
}

/// Bright to dark, so sorting visibly changes it
fn photo() -> RgbImage {
    RgbImage::from_fn(32, 4, |x, _| Rgb([255 - x as u8 * 8; 3]))
}

fn other_image() -> RgbImage {
    RgbImage::from_pixel(8, 8, Rgb([1, 2, 3]))
}

fn wait(app: &mut PixelSorterApp, ctx: &egui::Context, busy: impl Fn(&PixelSorterApp) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while busy(app) {
        assert!(Instant::now() < deadline, "timed out");
        app.poll_capture_task(ctx);
        app.poll_sort_job(ctx);
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn start_sort(app: &mut PixelSorterApp, ctx: &egui::Context) {
    app.sorting_params.threshold = 125.0;
    app.apply_pixel_sort(ctx);
}

fn saved_images(app: &PixelSorterApp) -> Vec<PathBuf> {
    list_sessions(&app.images_dir).into_iter().flat_map(|s| s.images).collect()
}

fn sorted_photo() -> RgbImage {
    image::imageops::flip_horizontal(&photo())
}

#[test]
fn closing_gallery_returns_to_the_edit() {
    let (mut app, _ctx) = app_with_photo("gallery");
    app.open_gallery();
    app.close_file_screens();
    assert_eq!(app.current_phase, Phase::Edit);
    assert!(app.has_unsaved_edit());

    app.start_new_photo_session();
    app.open_gallery();
    app.close_file_screens();
    assert_eq!(app.current_phase, Phase::Input);
    std::fs::remove_dir_all(&app.images_dir).unwrap();
}

#[test]
fn opening_another_image_asks_first() {
    let (mut app, ctx) = app_with_photo("open");
    app.open_gallery();
    app.request_edit_image(&ctx, other_image(), true);
    assert!(app.show_new_session_dialog);
    assert_eq!(app.original_image, Some(photo()));

    app.cancel_leave_edit();
    assert!(app.pending_open.is_none());
    assert_eq!(app.original_image, Some(photo()));

    app.request_edit_image(&ctx, other_image(), true);
    app.save_and_leave_edit(&ctx);
    assert_eq!(saved_images(&app).len(), 1);
    assert_eq!(app.original_image, Some(other_image()));
    assert!(!app.show_new_session_dialog && !app.has_unsaved_edit());

    // Nothing unsaved any more: opens directly
    app.request_edit_image(&ctx, photo(), true);
    assert_eq!(app.original_image, Some(photo()));
    std::fs::remove_dir_all(&app.images_dir).unwrap();
}

#[test]
fn saving_during_a_sort_stores_its_result() {
    let (mut app, ctx) = app_with_photo("sorting");
    start_sort(&mut app, &ctx);
    app.save_and_continue_iteration(&ctx);
    wait(&mut app, &ctx, |app| app.sort_job.is_some());

    let saved = saved_images(&app);
    assert_eq!(saved.len(), 1);
    assert_eq!(image::open(&saved[0]).unwrap().to_rgb8(), sorted_photo());
    assert!(!app.has_unsaved_edit());
    std::fs::remove_dir_all(&app.images_dir).unwrap();
}

#[test]
fn new_photo_during_a_sort_asks_and_saves_its_result() {
    let (mut app, ctx) = app_with_photo("leave");
    app.has_unsaved_changes = false;
    start_sort(&mut app, &ctx);
    app.request_new_photo_session();
    assert!(app.show_new_session_dialog);

    app.save_and_leave_edit(&ctx);
    wait(&mut app, &ctx, |app| app.sort_job.is_some());
    assert_eq!(app.current_phase, Phase::Input);
    assert_eq!(image::open(&saved_images(&app)[0]).unwrap().to_rgb8(), sorted_photo());
    std::fs::remove_dir_all(&app.images_dir).unwrap();
}

#[test]
fn failed_save_keeps_the_edit_and_says_so() {
    let (mut app, ctx) = app_with_photo("failed");
    let dir = app.images_dir.clone();
    // A file where the folder should be makes every save fail
    app.images_dir = dir.join("blocked");
    std::fs::write(&app.images_dir, b"x").unwrap();

    app.save_and_continue_iteration(&ctx);
    assert!(app.export_message.as_deref().unwrap().starts_with("❌ Save failed"));
    assert_eq!(app.iteration_counter, 0);

    app.request_new_photo_session();
    app.save_and_leave_edit(&ctx);
    assert_eq!(app.current_phase, Phase::Edit);
    assert!(app.has_unsaved_edit());
    std::fs::remove_dir_all(dir).unwrap();
}
