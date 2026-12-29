//! The video layer on the display's planes: the frame on the video plane
//! as it is, the UI on the plane above.

use super::*;

impl VideoLayer {
    /// The plane shows frames now: the UI goes over them on its own plane.
    pub fn on_plane(&self) -> bool {
        self.on_plane
    }

    /// The framebuffer of surface `i` of the player's table, made the first
    /// time it is shown. A new table (the player's decoder started again)
    /// lets go of the older ones.
    fn video_fb(
        &mut self,
        disp: &mut KmsDisplay,
        i: usize,
    ) -> Result<matte_display::kms::Placement, String> {
        let (gen, table) = self.ring.surfaces();
        if gen != self.table_gen {
            for f in self.imported.drain(..).flatten() {
                disp.release_video(f);
            }
            self.table_gen = gen;
        }
        let s = *table
            .get(i)
            .ok_or_else(|| format!("surface {i} isn't in the player's table"))?;
        if self.imported.len() < table.len() {
            self.imported.resize_with(table.len(), || None);
        }
        if self.imported[i].is_none() {
            let pidfd = self.pidfd.as_ref().ok_or("not a plane ring")?;
            let fds = take_fds(pidfd, &s.fds[..(s.planes as usize).min(4)])?;
            let fds: Vec<_> = fds.iter().map(|f| f.as_fd()).collect();
            let d = Dmabuf {
                width: s.width,
                height: s.height,
                fourcc: s.fourcc,
                modifier: s.modifier,
                planes: s.planes,
                offsets: s.offsets,
                pitches: s.pitches,
            };
            let fb = disp
                .import_video(&fds, &d)
                .map_err(|e| format!("{}: {e}", fourcc_name(s.fourcc)))?;
            self.imported[i] = Some(fb);
        }
        let f = self.ring.plane_frame(self.shown.ok_or("no frame")?);
        Ok(Placement {
            fb: self.imported[i].as_ref().unwrap().handle(),
            src: f.src,
            dst: placed(self.bounds, f.dst, (self.width as u32, self.height as u32)),
            encoding: match f.encoding {
                Encoding::Bt601 => 0,
                Encoding::Bt709 => 1,
                Encoding::Bt2020 => 2,
            },
            full_range: f.full_range,
        })
    }

    /// Put the current frame on the video plane and the UI over it (`ui`:
    /// the UI was drawn again since the last time), and wait for the
    /// screen. The frames shown before it are free for the player then.
    pub fn present_planes(&mut self, disp: &mut KmsDisplay, ui: bool) -> PlaneOutcome {
        match self.plane_commit(disp, None, |v, disp| v.cpu_ui_plane(disp, ui)) {
            Ok(Some(UiPlane::New)) => {
                self.ui_parity ^= 1;
                PlaneOutcome::Shown
            }
            Ok(_) => PlaneOutcome::Shown,
            Err(why) => self.refuse(why),
        }
    }

    /// The same with the UI plane's buffer drawn by the GPU: `ui`, a new
    /// one, or the one shown (None), and the fence its drawing ends with.
    /// Whether `ui` went up: if not, the caller has it back.
    pub fn present_planes_gpu(
        &mut self,
        disp: &mut KmsDisplay,
        ui: Option<GpuBuffer>,
        fence: Option<BorrowedFd<'_>>,
    ) -> (PlaneOutcome, bool) {
        let plane = ui.map_or(UiPlane::Same, UiPlane::Gpu);
        match self.plane_commit(disp, fence, |_, _| Ok(plane)) {
            Ok(Some(_)) => (PlaneOutcome::Shown, ui.is_some()),
            Ok(None) => (PlaneOutcome::Shown, false),
            Err(why) => (self.refuse(why), false),
        }
    }

    /// The current frame on the video plane, with what `ui` says of the
    /// UI plane (and the fence a new GPU buffer of it waits for), and wait
    /// for the screen. None if there is no frame yet; why the display
    /// refused, if it did.
    fn plane_commit(
        &mut self,
        disp: &mut KmsDisplay,
        ui_fence: Option<BorrowedFd<'_>>,
        ui: impl FnOnce(&mut Self, &mut KmsDisplay) -> Result<UiPlane, String>,
    ) -> Result<Option<UiPlane>, String> {
        let Some(slot) = self.shown else {
            return Ok(None);
        };
        if self.ring.plane_frame(slot).hdr.is_some() {
            return Err("HDR to tone-map, which a plane can't".into());
        }
        let surface = self.ring.plane_frame(slot).surface as usize;
        let placement = self.video_fb(disp, surface)?;
        // Each new kind of picture (format, size, place) is tried first.
        let fourcc = self
            .ring
            .surfaces()
            .1
            .get(surface)
            .map(|s| s.fourcc)
            .unwrap_or(0);
        let key = (fourcc, self.table_gen, placement.src, placement.dst);
        if !self.accepted.contains(&key) {
            if let Err(e) = disp.test_planes(&placement) {
                return Err(format!(
                    "{} {}x{} to {}x{}: {e}",
                    fourcc_name(fourcc),
                    placement.src[2],
                    placement.src[3],
                    placement.dst.2,
                    placement.dst.3
                ));
            }
            log::info!(
                "video: {} {}x{} on the video plane at {}x{}+{}+{}",
                fourcc_name(fourcc),
                placement.src[2],
                placement.src[3],
                placement.dst.2,
                placement.dst.3,
                placement.dst.0,
                placement.dst.1
            );
            self.accepted.push(key);
        }
        let ui_plane = ui(self, disp)?;
        self.sync_hdr10_plus(disp);
        disp.present_planes(&placement, ui_plane, ui_fence)
            .map_err(|e| format!("commit: {e}"))?;
        self.on_plane = true;
        self.ring.release_shown_except(slot);
        Ok(Some(ui_plane))
    }

    /// The UI plane drawn by the CPU: the rows of the overlay (and the
    /// subtitles under it) that changed, into its back buffer; off when
    /// nothing of either shows.
    fn cpu_ui_plane(&mut self, disp: &mut KmsDisplay, ui: bool) -> Result<UiPlane, String> {
        let slot = self.shown.ok_or("no frame")?;
        if !self.on_plane {
            // The UI plane's buffers start clear: all of the UI goes in.
            self.ui_dirty.fill(0b11);
            self.ui_parity = 0;
        }
        // Other subtitles: their rows and the old ones' change.
        let subtitles = self.ring.plane_frame(slot).subtitles;
        if subtitles != self.subtitles {
            for l in [self.subtitles, subtitles].into_iter().flatten() {
                let end = (l.rows.1 as usize).min(self.height);
                for d in &mut self.ui_dirty[(l.rows.0 as usize).min(end)..end] {
                    *d = 0b11;
                }
            }
            self.subtitles = subtitles;
        }
        let visible = self.subtitles.is_some() || self.rows.iter().any(|&r| r);
        Ok(if !visible {
            UiPlane::Off
        } else if ui
            || !self.on_plane
            || self.ui_dirty.iter().any(|d| d & (1 << self.ui_parity) != 0)
        {
            self.draw_ui_plane(disp)
                .map_err(|e| format!("no UI plane buffer: {e}"))?;
            UiPlane::New
        } else {
            UiPlane::Same
        })
    }

    /// The rows of the UI (over the subtitles) that changed since this
    /// buffer was last drawn, into the UI plane's back buffer (ARGB8888,
    /// premultiplied).
    fn draw_ui_plane(&mut self, disp: &mut KmsDisplay) -> std::io::Result<()> {
        let bit = 1u8 << self.ui_parity;
        let (px, stride) = disp.ui_plane_buffer()?;
        let w = self.width.min(stride);
        let sub_stride = self.ring.stride() / 4;
        let subs = self.subtitles.map(|l| {
            let b = self.ring.subtitle_buffer(l.buffer as usize);
            (l.rows, unsafe {
                std::slice::from_raw_parts(b.as_ptr() as *const u32, b.len() / 4)
            })
        });
        for y in 0..self.height.min(px.len() / stride.max(1)) {
            if self.ui_dirty[y] & bit == 0 {
                continue;
            }
            self.ui_dirty[y] &= !bit;
            let out = &mut px[y * stride..y * stride + w];
            let sub = subs
                .filter(|(rows, _)| (rows.0 as usize..rows.1 as usize).contains(&y))
                .map(|(_, b)| &b[y * sub_stride..y * sub_stride + w.min(sub_stride)]);
            match (self.rows[y], sub) {
                (false, None) => out.fill(0),
                (false, Some(s)) => out[..s.len()].copy_from_slice(s),
                (true, sub) => {
                    let ov = &self.overlay[y * self.width..y * self.width + w];
                    let hdr = self
                        .hdr
                        .is_some()
                        .then(|| &self.ui_hdr[y * self.width..y * self.width + w]);
                    for (x, (o, p)) in out.iter_mut().zip(ov).enumerate() {
                        let ui = match hdr {
                            Some(h) => argb_from10(h[x], p.alpha),
                            None => argb(p),
                        };
                        *o = match sub.and_then(|s| s.get(x)) {
                            Some(&s) if s != 0 => over(ui, s),
                            _ => ui,
                        };
                    }
                }
            }
        }
        Ok(())
    }

    fn refuse(&mut self, why: String) -> PlaneOutcome {
        self.refused = true;
        PlaneOutcome::Refused(why)
    }
}
