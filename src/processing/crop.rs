use std::sync::Arc;
use crate::PixelSorterApp;
use crate::processing::image_ops::{apply_tint_to_image, SortOutput, SortTarget};

impl PixelSorterApp {
    /// Crop the image to the crop rectangle and sort it in the background;
    /// the result becomes the new source image (see poll_sort_job)
    pub fn apply_crop_and_sort(&mut self, ctx: &egui::Context) {
        if matches!(&self.sort_job, Some(job) if job.target == SortTarget::Crop) {
            return; // Already applying a crop
        }
        if self.pending_save.is_some() {
            // Cropping replaces the running sort, which the save still needs
            self.show_message("⏳ Still saving, try again");
            return;
        }
        let (Some(original), Some(crop_rect)) = (&self.original_image, self.crop_rect) else {
            return;
        };

        // The crop_rect is already in image pixel coordinates (set in render_crop_overlay)
        // No need for coordinate conversion - just clamp to image bounds
        let (image_width, image_height) = original.dimensions();
        let crop_min_x = crop_rect.min.x.clamp(0.0, image_width as f32) as u32;
        let crop_min_y = crop_rect.min.y.clamp(0.0, image_height as f32) as u32;
        let crop_max_x = crop_rect.max.x.clamp(0.0, image_width as f32) as u32;
        let crop_max_y = crop_rect.max.y.clamp(0.0, image_height as f32) as u32;

        // Ensure valid crop dimensions
        let crop_width = crop_max_x.saturating_sub(crop_min_x);
        let crop_height = crop_max_y.saturating_sub(crop_min_y);
        if crop_width == 0 || crop_height == 0 {
            return;
        }

        let cropped = image::imageops::crop_imm(original, crop_min_x, crop_min_y, crop_width, crop_height).to_image();

        // Apply pixel sorting to the cropped region; any preview sort of the
        // uncropped image is now obsolete
        let algorithm = self.current_algorithm;
        let params = self.sorting_params.clone();
        let tint_hue = self.active_tint();
        let pixel_sorter = Arc::clone(&self.pixel_sorter);
        self.cancel_sort();
        self.start_sort_job(ctx, SortTarget::Crop, move || {
            let source = pixel_sorter.sort_pixels(&cropped, algorithm, &params)?;
            // Only the shown image is tinted, so changing the hue later doesn't stack tints
            let mut result = source.clone();
            if let Some(hue) = tint_hue {
                apply_tint_to_image(&mut result, hue);
            }
            Ok(SortOutput { result, new_source: Some(source) })
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::processing::PixelSorter;
    use image::{Rgb, RgbImage};
    use std::time::{Duration, Instant};

    #[test]
    fn crop_keeps_the_tint_out_of_the_source() {
        let ctx = egui::Context::default();
        let mut app = PixelSorterApp::new(Arc::new(PixelSorter::new()), None);
        app.original_image = Some(RgbImage::from_pixel(20, 10, Rgb([200, 100, 50])));
        app.sorting_params.color_tint = 120.0;
        app.tint_enabled = true;
        app.crop_rect = Some(egui::Rect::from_min_max(egui::pos2(5.0, 0.0), egui::pos2(15.0, 10.0)));

        app.apply_crop_and_sort(&ctx);
        let deadline = Instant::now() + Duration::from_secs(5);
        while app.sort_job.is_some() {
            assert!(Instant::now() < deadline, "timed out");
            app.poll_sort_job(&ctx);
            std::thread::sleep(Duration::from_millis(1));
        }

        let source = RgbImage::from_pixel(10, 10, Rgb([200, 100, 50]));
        let mut tinted = source.clone();
        apply_tint_to_image(&mut tinted, 120.0);
        assert_ne!(tinted, source);
        assert_eq!(app.original_image, Some(source));
        assert_eq!(app.processed_image, Some(tinted));
    }
}
