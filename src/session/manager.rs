use crate::PixelSorterApp;
use crate::session::library;
use crate::ui::background::{take_finished, BackgroundTask};
use eframe::egui;
use std::path::PathBuf;
use chrono::{DateTime, Local};
use crate::processing::SortingAlgorithm;

/// What happens once the current result has been saved
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AfterSave {
    /// Keep sorting, with the saved image as the new source
    Continue,
    /// Go on to the image waiting in `pending_open`, or to the camera
    Leave,
}

/// Outcome of a USB export, shown to the user as a toast
pub struct UsbExportResult {
    message: String,
    /// Session folders deleted after copying
    deleted_sessions: Vec<PathBuf>,
}

impl PixelSorterApp {
    fn auto_save_image(&mut self, image: &image::RgbImage, algorithm: &SortingAlgorithm) -> Result<PathBuf, Box<dyn std::error::Error>> {
        // Create session folder if this is the first save
        if self.current_session_folder.is_none() {
            let now: DateTime<Local> = Local::now();
            let session_folder = format!("session_{}", now.format("%Y%m%d_%H%M%S"));
            self.current_session_folder = Some(session_folder.clone());
            self.iteration_counter = 0;
        }
        
        // Create session directory
        let session_dir = self.images_dir.join(self.current_session_folder.as_ref().unwrap());
        std::fs::create_dir_all(&session_dir)?;
        
        let iteration = self.iteration_counter + 1;
        
        // Generate iteration-based filename
        let filename = format!("edit_{:03}_{}.png", 
            iteration,
            algorithm.name().to_lowercase()
        );
        
        let save_path = session_dir.join(filename);
        // Encode first, then write in one go: unlike `image.save`, this reports
        // every write error (e.g. a full disk)
        let mut png = std::io::Cursor::new(Vec::new());
        image.write_to(&mut png, image::ImageOutputFormat::Png)?;
        if let Err(e) = std::fs::write(&save_path, png.get_ref()) {
            let _ = std::fs::remove_file(&save_path); // Don't leave a broken image behind
            return Err(e.into());
        }
        self.iteration_counter = iteration;
        self.has_unsaved_changes = false;
        
        // Return the path for potential loading in next iteration
        Ok(save_path)
    }

    /// Open the export dialog with all saved sessions selected
    pub fn open_usb_export_dialog(&mut self) {
        self.usb_export_choices = library::list_sessions(&self.images_dir)
            .into_iter()
            .map(|session| (session, true))
            .collect();
        self.usb_export_delete_after = false;
        self.show_usb_export_dialog = true;
    }

    /// Copy the selected sessions to the USB drive in the background
    pub fn start_usb_export(&mut self, ctx: &egui::Context) {
        if self.usb_export_task.is_some() {
            return; // Export already running
        }
        let sessions: Vec<PathBuf> = self
            .usb_export_choices
            .iter()
            .filter(|(_, selected)| *selected)
            .map(|(session, _)| session.path.clone())
            .collect();
        if sessions.is_empty() {
            self.show_message("❌ Nothing selected to export");
            return;
        }
        let delete_after = self.usb_export_delete_after;
        log::info!("USB export of {} sessions started (delete_after: {})", sessions.len(), delete_after);
        self.show_message("⏳ Copying to USB...");
        self.usb_export_task = Some(BackgroundTask::spawn(ctx, "usb-export", move || {
            Self::export_to_usb(&sessions, delete_after)
        }));
    }

    /// Show the outcome of a finished USB export
    pub fn poll_usb_export(&mut self) {
        match take_finished(&mut self.usb_export_task) {
            Some(Some(result)) => {
                let current_deleted = self.current_session_folder.as_ref().is_some_and(|current| {
                    result.deleted_sessions.iter().any(|path| path.file_name().is_some_and(|name| name == current.as_str()))
                });
                if current_deleted {
                    // Reset session since its folder was deleted
                    self.current_session_folder = None;
                    self.iteration_counter = 0;
                }
                self.show_message(result.message);
            }
            Some(None) => self.show_message("❌ Export failed unexpectedly"),
            None => {}
        }
    }

    /// Copy sessions to USB and optionally delete the local copies.
    /// Runs on a background thread.
    fn export_to_usb(sessions: &[PathBuf], delete_after: bool) -> UsbExportResult {
        let failed = |message: String| UsbExportResult { message, deleted_sessions: Vec::new() };

        let Some(usb_path) = crate::system::usb::find_writable_usb_mount() else {
            return failed("❌ Export failed: No writable USB drive found".to_string());
        };
        let dest_path = usb_path.join("pixelsort_export");
        let copied_files = match library::copy_sessions(sessions, &dest_path) {
            Ok(files) => files,
            Err(e) => return failed(format!("❌ Export failed: Copy failed: {}", e)),
        };
        let copied = copied_files.len();
        log::info!("Copied {} files to USB: {}", copied, dest_path.display());

        if !delete_after {
            return UsbExportResult { message: format!("✔ Exported {} images to USB!", copied), deleted_sessions: Vec::new() };
        }
        let deletion = library::delete_copied(&copied_files);
        // Folders that received a new edit during the export are still there
        let deleted_sessions: Vec<PathBuf> = sessions.iter().filter(|session| !session.exists()).cloned().collect();
        if let Err(e) = deletion {
            log::error!("Failed to delete exported images: {}", e);
            return UsbExportResult { message: format!("⚠ Exported but deletion failed: {}", e), deleted_sessions };
        }
        log::info!("Deleted {} exported sessions", deleted_sessions.len());
        UsbExportResult { message: format!("✔ Exported {} images and deleted local copies!", copied), deleted_sessions }
    }

    /// Whether leaving Edit would lose work, including a change still being sorted
    pub fn has_unsaved_edit(&self) -> bool {
        let sorting_change = self.sort_pending || self.sort_job.as_ref().is_some_and(|job| job.marks_unsaved);
        self.processed_image.is_some() && (self.has_unsaved_changes || sorting_change)
    }

    /// "New" button: start over, asking first if the current image has unsaved edits
    pub fn request_new_photo_session(&mut self) {
        if self.has_unsaved_edit() {
            self.pending_open = None;
            self.show_new_session_dialog = true;
        } else {
            self.start_new_photo_session();
        }
    }

    /// Drop the current edit and go to the waiting image, or to the camera
    pub fn leave_edit(&mut self, ctx: &egui::Context) {
        self.show_new_session_dialog = false;
        match self.pending_open.take() {
            Some((image, saved)) => self.edit_image(ctx, image, saved),
            None => self.start_new_photo_session(),
        }
    }

    /// Stay on the current edit
    pub fn cancel_leave_edit(&mut self) {
        self.show_new_session_dialog = false;
        self.pending_open = None;
        if self.pending_save == Some(AfterSave::Leave) {
            self.pending_save = None;
        }
    }

    /// If a sort is running, save when it finishes instead of storing an outdated result
    fn defer_save(&mut self, after: AfterSave) -> bool {
        if self.sort_job.is_none() {
            return false;
        }
        self.pending_save = Some(after);
        self.show_message("⏳ Saving...");
        true
    }

    /// Save the current result (as an iteration of this session), then leave it
    pub fn save_and_leave_edit(&mut self, ctx: &egui::Context) {
        if self.defer_save(AfterSave::Leave) {
            return;
        }
        let Some(processed) = self.processed_image.clone() else {
            self.leave_edit(ctx);
            return;
        };
        let algorithm = self.current_algorithm;
        match self.auto_save_image(&processed, &algorithm) {
            Ok(path) => {
                log::info!("Saved {} before leaving the edit", path.display());
                self.show_message("✔ Saved");
                self.leave_edit(ctx);
            }
            Err(e) => {
                // Stay on the image so nothing is lost
                log::error!("Failed to save before leaving the edit: {}", e);
                self.show_message(format!("❌ Save failed: {}", e));
                self.cancel_leave_edit();
            }
        }
    }

    pub fn start_new_photo_session(&mut self) {
        // Reset session state
        self.cancel_sort();
        self.has_unsaved_changes = false;
        self.show_new_session_dialog = false;
        self.iteration_counter = 0;
        self.current_session_folder = None;
        self.original_image = None;
        self.processed_image = None;
        self.camera_texture = None;
        self.processed_texture = None;
        self.last_camera_update = None; // Reset camera timer to immediately start fresh
        self.current_phase = crate::ui::Phase::Input; // Return to Input phase

        // Restart camera streaming for new session
        if let Some(ref camera) = self.camera_controller {
            if let Ok(mut camera_lock) = camera.try_lock() {
                let _ = camera_lock.start_streaming();
            }
        }
    }

    /// Save the current result and use it as the source for the next round of sorting
    pub fn save_and_continue_iteration(&mut self, ctx: &egui::Context) {
        if self.defer_save(AfterSave::Continue) {
            return;
        }
        let Some(processed) = self.processed_image.clone() else {
            return;
        };
        let algorithm = self.current_algorithm;
        if let Err(e) = self.auto_save_image(&processed, &algorithm) {
            log::error!("Failed to save iteration: {}", e);
            self.show_message(format!("❌ Save failed: {}", e));
            return;
        }
        self.show_message(format!("✔ Saved · edit {:03}", self.iteration_counter));

        // The saved image (with its tint baked in) becomes the new source. Reset
        // the tint so it isn't applied again on top on the next pass.
        self.original_image = Some(processed);
        self.sorting_params.color_tint = 0.0;
        self.tint_enabled = false;

        // Re-sort the new source for preview. This automatic re-sort isn't a new edit.
        self.apply_pixel_sort(ctx);
        if let Some(job) = &mut self.sort_job {
            job.marks_unsaved = false;
        }
    }
}