//! What apps draw: their frames, in memory or on the GPU, and the
//! display telling when they are on screen.

use super::*;

impl Shell {
    /// A frame from an app.
    pub(in crate::app) fn app_frame(
        &mut self,
        generation: u64,
        frame: slint::SharedPixelBuffer<slint::Rgba8Pixel>,
    ) {
        let top = self.apps.running.last().map(|r| r.generation);
        let Some(r) = self
            .apps
            .running
            .iter_mut()
            .chain(self.live.background.iter_mut())
            .find(|r| r.generation == generation)
        else {
            return;
        };
        let image = slint::Image::from_rgba8_premultiplied(frame);
        let first = r.frame.is_none();
        if first {
            log::info!("apps: {} drew its first frame", r.id);
        }
        r.frame = Some(image.clone());
        if top == Some(generation) {
            if let Some(ui) = self.ui.upgrade() {
                ui.set_app_frame(image);
                ui.set_app_has_frame(true);
            }
        }
        if first {
            self.setup_drew(Some(generation));
        }
    }

    /// A frame an app's GPU drew (decision 0044): its buffer as an image
    /// (imported the first time). The buffer it replaces goes back to the
    /// app, and the next frame is asked for, once the screen shows this
    /// one ([`Self::apps_presented`]); at once when it isn't on screen.
    pub(in crate::app) fn app_gpu_frame(
        &mut self,
        generation: u64,
        buffer: u32,
        import: Option<std::sync::Arc<crate::app::AppBuffer>>,
    ) {
        let top = self.apps.running.last().map(|r| r.generation);
        let image = self.host.app_buffer(generation, buffer, import.as_deref());
        let Some(r) = self
            .apps
            .running
            .iter_mut()
            .chain(self.live.background.iter_mut())
            .find(|r| r.generation == generation)
        else {
            return;
        };
        let image = match image {
            Ok(i) => i,
            Err(e) => {
                log::warn!("apps: {}: its GPU frame can't be shown: {e}", r.id);
                r.send(&AppEvent::Release { buffer });
                r.send(&AppEvent::FrameDone);
                return;
            }
        };
        let first = r.frame.is_none();
        if first {
            log::info!("apps: {} drew its first frame (on the GPU)", r.id);
        }
        r.frame = Some(image.clone());
        let old = r.gpu_buffer.replace(buffer).filter(|&b| b != buffer);
        if top == Some(generation) {
            if let Some(ui) = self.ui.upgrade() {
                ui.set_app_frame(image);
                ui.set_app_has_frame(true);
            }
            self.apps.gpu_pending.push((generation, old));
        } else {
            if let Some(b) = old {
                r.send(&AppEvent::Release { buffer: b });
            }
            r.send(&AppEvent::FrameDone);
        }
        if first {
            self.setup_drew(Some(generation));
        }
    }

    /// A frame is on screen: GPU frames put up before it are shown, the
    /// buffers they replaced are the apps' again, and their next frame is
    /// due.
    pub fn apps_presented(&mut self) {
        for (generation, old) in std::mem::take(&mut self.apps.gpu_pending) {
            if let Some(r) = self
                .apps
                .running
                .iter()
                .chain(self.live.background.iter())
                .find(|r| r.generation == generation)
            {
                if let Some(b) = old {
                    r.send(&AppEvent::Release { buffer: b });
                }
                r.send(&AppEvent::FrameDone);
            }
        }
    }
}
