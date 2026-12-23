use anyhow::{anyhow, Result};
use image::{RgbImage, ImageBuffer};
use std::path::Path;
use std::io::Read;
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::thread;
use std::process::Command;
use std::time::{Duration, Instant};

/// Max decoded frames buffered between the stream thread and the UI
const FRAME_QUEUE_CAPACITY: usize = 2;
/// Pause before restarting a preview stream that failed or ended by itself
const STREAM_RETRY_DELAY: Duration = Duration::from_secs(5);

/// Camera controller for Raspberry Pi Camera v1.5 using libcamera
/// Uses streaming approach for live preview + on-demand still capture
pub struct CameraController {
    /// Camera settings for still capture
    capture_width: u32,
    capture_height: u32,
    quality: u8,
    /// Preview settings (lower resolution for speed)
    preview_width: u32,
    preview_height: u32,
    /// Temporary file paths
    temp_capture_path: String,
    /// Whether rpicam commands are available
    is_available: bool,
    /// Streaming camera process for live preview
    stream_process: Option<std::process::Child>,
    /// Channel for receiving frames from streaming thread
    frame_receiver: Option<Receiver<RgbImage>>,
    /// Channel for sending frames to main thread
    frame_sender: Option<SyncSender<RgbImage>>,
    /// Streaming thread handle
    stream_thread: Option<thread::JoinHandle<()>>,
    /// Whether streaming is active
    streaming_active: bool,
    /// Don't restart a failed stream before this time
    retry_at: Option<Instant>,
}

impl CameraController {
    /// Create a new camera controller
    pub fn new() -> Result<Self> {
        let mut controller = CameraController {
            // Match screen resolution for consistent display
            capture_width: 1024,
            capture_height: 600,
            quality: 90,  // High quality for pixel sorting
            // Match screen resolution (1024x600) for full-screen preview
            preview_width: 1024,
            preview_height: 600,
            temp_capture_path: "/tmp/pixelsort_capture.jpg".to_string(),
            is_available: false,
            stream_process: None,
            frame_receiver: None,
            frame_sender: None,
            stream_thread: None,
            streaming_active: false,
            retry_at: None,
        };

        controller.initialize()?;
        Ok(controller)
    }

    /// Initialize the camera by checking if rpicam-still is available
    pub fn initialize(&mut self) -> Result<()> {
        // Check if rpicam-still command is available
        match Command::new("rpicam-still").arg("--help").output() {
            Ok(_) => {
                self.is_available = true;
                log::info!("Raspberry Pi Camera initialized successfully (using rpicam-still)");
                Ok(())
            }
            Err(_) => {
                // Try legacy raspistill as fallback
                match Command::new("raspistill").arg("-?").output() {
                    Ok(_) => {
                        self.is_available = true;
                        log::info!("Raspberry Pi Camera initialized successfully (using legacy raspistill)");
                        Ok(())
                    }
                    Err(e) => {
                        log::error!("Camera initialization failed - neither rpicam-still nor raspistill found: {}", e);
                        self.is_available = false;
                        Ok(()) // Don't fail completely, just disable camera
                    }
                }
            }
        }
    }

    /// Start continuous camera streaming for live preview
    pub fn start_streaming(&mut self) -> Result<()> {
        if !self.is_available || self.streaming_active {
            return Ok(());
        }

        // Bounded channel: if the UI isn't consuming frames (splash, sleep, other
        // phases) new frames are dropped instead of piling up in memory
        let (sender, receiver) = mpsc::sync_channel(FRAME_QUEUE_CAPACITY);
        self.frame_sender = Some(sender);
        self.frame_receiver = Some(receiver);

        // Start streaming process
        let process = Command::new("rpicam-vid")
            .args([
                "--output", "-",  // Output to stdout
                "--width", &self.preview_width.to_string(),
                "--height", &self.preview_height.to_string(),
                "--framerate", "30",  // 30 FPS streaming
                "--codec", "mjpeg",  // MJPEG for individual frames
                "--nopreview",
                "--timeout", "0",  // Stream indefinitely
                "--flush", "1",    // Flush each frame
            ])
            .stdout(std::process::Stdio::piped())
            .spawn()?;

        self.stream_process = Some(process);

        // Start background thread to read frames
        let frame_sender = self.frame_sender.as_ref().unwrap().clone();
        let mut stdout = self.stream_process.as_mut().unwrap().stdout.take().unwrap();

        let stream_thread = thread::spawn(move || {
            let mut buffer = Vec::new();

            loop {
                let mut temp_buf = [0u8; 4096];
                match stdout.read(&mut temp_buf) {
                    Ok(0) => break, // EOF
                    Ok(n) => {
                        buffer.extend_from_slice(&temp_buf[..n]);

                        // Look for JPEG markers
                        while let Some(start_pos) = buffer.windows(2).position(|w| w == [0xFF, 0xD8]) {
                            if let Some(end_pos) = buffer[start_pos + 2..].windows(2).position(|w| w == [0xFF, 0xD9]) {
                                let jpeg_end = start_pos + 2 + end_pos + 2;
                                if jpeg_end <= buffer.len() {
                                    let jpeg_data = &buffer[start_pos..jpeg_end];

                                    // Decode JPEG frame
                                    if let Ok(img) = image::load_from_memory_with_format(jpeg_data, image::ImageFormat::Jpeg) {
                                        let rgb_img = img.to_rgb8();
                                        // Send frame to main thread (non-blocking, drop if queue is full)
                                        if let Err(TrySendError::Disconnected(_)) = frame_sender.try_send(rgb_img) {
                                            return;
                                        }
                                    }

                                    // Remove processed data
                                    buffer.drain(0..jpeg_end);
                                } else {
                                    break; // Incomplete frame
                                }
                            } else {
                                break; // No end marker found
                            }
                        }
                    }
                    Err(_) => break,
                }
            }
        });

        self.stream_thread = Some(stream_thread);
        self.streaming_active = true;

    log::info!("Camera streaming started at {}x{} @ 30 FPS", self.preview_width, self.preview_height);
        Ok(())
    }

    /// Stop camera streaming
    pub fn stop_streaming(&mut self) {
        self.streaming_active = false;

        // Kill the streaming process
        if let Some(mut process) = self.stream_process.take() {
            let _ = process.kill();
            let _ = process.wait();
        }

        // Join the streaming thread
        if let Some(thread) = self.stream_thread.take() {
            let _ = thread.join();
        }

        // Clear channels
        self.frame_sender = None;
        self.frame_receiver = None;

        log::info!("Camera streaming stopped");
    }

    /// Get the newest live preview frame from the streaming camera.
    /// Returns `None` when no new frame has arrived since the last call, so the
    /// caller keeps showing the previous frame instead of a placeholder.
    pub fn get_fast_preview_image(&mut self) -> Result<Option<RgbImage>> {
        if !self.is_available {
            return self.get_test_pattern().map(Some);
        }

        // The reader thread only ends by itself when the camera process has stopped
        if self.streaming_active && self.stream_thread.as_ref().is_some_and(|thread| thread.is_finished()) {
            log::warn!("Camera stream ended unexpectedly, restarting it in {:?}", STREAM_RETRY_DELAY);
            self.stop_streaming();
            self.retry_at = Some(Instant::now() + STREAM_RETRY_DELAY);
        }

        // Start streaming if not already active
        if !self.streaming_active {
            if self.retry_at.is_some_and(|at| Instant::now() < at) {
                return Ok(None);
            }
            self.retry_at = None;
            if let Err(e) = self.start_streaming() {
                log::error!("Could not start the camera stream: {}", e);
                self.retry_at = Some(Instant::now() + STREAM_RETRY_DELAY);
                return Err(e);
            }
        }

        // Drain old frames, keep only the latest
        let mut latest_frame = None;
        if let Some(receiver) = &self.frame_receiver {
            while let Ok(frame) = receiver.try_recv() {
                latest_frame = Some(frame);
            }
        }

        Ok(latest_frame)
    }

    /// Get animated test pattern when camera not available
    fn get_test_pattern(&self) -> Result<RgbImage> {
        let time = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs_f32();
        
        let img = ImageBuffer::from_fn(self.preview_width, self.preview_height, |x, y| {
            let r = ((x as f32 / self.preview_width as f32 * 255.0) + (time * 50.0).sin() * 50.0) as u8;
            let g = ((y as f32 / self.preview_height as f32 * 255.0) + (time * 30.0).cos() * 50.0) as u8;
            let b = (((x + y) as f32 / (self.preview_width + self.preview_height) as f32 * 255.0) + (time * 70.0).sin() * 50.0) as u8;
            image::Rgb([r.saturating_add(100), g.saturating_add(100), b.saturating_add(100)])
        });
        Ok(img)
    }

    /// Take a high-quality snapshot for pixel sorting
    pub fn capture_snapshot(&self) -> Result<RgbImage> {
        if !self.is_available {
            return Err(anyhow!("Camera not available"));
        }

        // Remove any existing capture file
        if Path::new(&self.temp_capture_path).exists() {
            let _ = std::fs::remove_file(&self.temp_capture_path);
        }

        // Take a high-quality snapshot using the working approach
        let result = Command::new("rpicam-still")
            .args([
                "-o", &self.temp_capture_path,
                "--width", &self.capture_width.to_string(),
                "--height", &self.capture_height.to_string(),
                "--quality", &self.quality.to_string(),
                "--immediate",
                "--nopreview",
                "--timeout", "1000"  // 1 second for high quality
            ])
            .output();

        match result {
            Ok(output) => {
                if !output.status.success() {
                    return Err(anyhow!("rpicam-still failed"));
                }
            }
            Err(e) => {
                return Err(anyhow!("Command execution failed: {}", e));
            }
        }

        // Load and return the captured image
        match image::open(&self.temp_capture_path) {
            Ok(img) => {
                let rgb_img = img.to_rgb8();
                // Clean up temp file
                let _ = std::fs::remove_file(&self.temp_capture_path);
                Ok(rgb_img)
            }
            Err(e) => {
                Err(anyhow!("Failed to load snapshot: {}", e))
            }
        }
    }

}

impl Drop for CameraController {
    fn drop(&mut self) {
        // Stop streaming process
        self.stop_streaming();

        // Clean up any remaining temp files
        if Path::new(&self.temp_capture_path).exists() {
            let _ = std::fs::remove_file(&self.temp_capture_path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ended_stream_is_restarted_after_a_pause() {
        let mut camera = CameraController::new().unwrap();
        camera.is_available = true;
        camera.streaming_active = true;
        let ended = thread::spawn(|| {});
        while !ended.is_finished() {
            thread::sleep(Duration::from_millis(1));
        }
        camera.stream_thread = Some(ended);

        // Notices the ended stream and waits instead of restarting on every frame
        assert!(camera.get_fast_preview_image().unwrap().is_none());
        assert!(!camera.streaming_active && camera.stream_thread.is_none());
        assert!(camera.retry_at.is_some_and(|at| at > Instant::now()));
        assert!(camera.get_fast_preview_image().unwrap().is_none());
        assert!(!camera.streaming_active);

        // After the pause it tries again: running, or waiting again without rpicam-vid
        camera.retry_at = Some(Instant::now());
        let restarted = camera.get_fast_preview_image().is_ok();
        assert_eq!(camera.streaming_active, restarted);
        assert_eq!(camera.retry_at.is_some(), !restarted);
    }
}
