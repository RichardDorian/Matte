//! The output itself: blanking, variable refresh rate, mode switches
//! and the HDR signal, alone or in one atomic commit.

use super::buffers::{scanout_buffer, Buffers};
use super::{enum_value, find_prop, to_mode, KmsDisplay, Present};
use crate::hdr::{self, Eotf, Mastering, SdrInHdr};
use crate::hdr10plus;
use crate::modes::Mode;
use drm::control::Device as ControlDevice;
use std::io;

impl KmsDisplay {
    /// Blank the screen (standby). The TV sees "no signal".
    pub fn blank(&mut self) -> io::Result<()> {
        self.leave_planes()?;
        self.card.set_crtc(self.crtc, None, (0, 0), &[], None)
    }

    /// Light the screen again with the last presented frame.
    pub fn unblank(&mut self) -> io::Result<()> {
        let front = self.front_fb();
        self.card.set_crtc(
            self.crtc,
            Some(front),
            (0, 0),
            &[self.connector],
            Some(self.current),
        )
    }

    /// Turn variable refresh rate on or off (CRTC property `VRR_ENABLED`).
    /// While on, the TV refreshes when a frame is flipped, within its VRR
    /// range, so presenting at the content's cadence sets the refresh rate.
    pub fn set_vrr(&mut self, on: bool) -> io::Result<()> {
        if on == self.vrr_on {
            return Ok(());
        }
        if on && !self.info.vrr_capable {
            return Err(io::Error::other(
                "this output can't do variable refresh rate",
            ));
        }
        let prop = find_prop(&self.card, self.crtc, "VRR_ENABLED")
            .ok_or_else(|| io::Error::other("the driver has no VRR_ENABLED property"))?;
        self.card.set_property(self.crtc, prop, on as u64)?;
        self.vrr_on = on;
        log::info!(
            "display: variable refresh rate {}",
            if on { "on" } else { "off" }
        );
        Ok(())
    }

    /// Make `mode` the UI mode (the user picked a resolution or refresh
    /// rate) and switch to it now.
    pub fn set_ui_mode(&mut self, mode: Mode) -> io::Result<()> {
        if mode != self.info.mode {
            self.set_mode(mode)?;
        }
        self.ui_mode = mode;
        Ok(())
    }

    /// Switch mode. At the same resolution only the timing changes (playback
    /// mode matching); a new resolution gets new scanout buffers, starting
    /// black, and [`Self::size`] changes: the caller redraws everything.
    pub fn set_mode(&mut self, mode: Mode) -> io::Result<()> {
        self.leave_planes()?;
        let m = *self
            .drm_modes
            .iter()
            .find(|m| to_mode(m) == mode)
            .ok_or_else(|| io::Error::other("mode not offered by the display"))?;
        if mode.size() != self.info.mode.size() {
            let bufs = self.new_buffers(mode.size(), self.hdr.is_some())?;
            self.install_buffers(bufs, m)?;
            self.info.mode = mode;
            log::info!("display: now {}", mode.label());
            return Ok(());
        }
        let front = self.front_fb();
        self.card
            .set_crtc(self.crtc, Some(front), (0, 0), &[self.connector], Some(m))?;
        self.current = m;
        self.info.mode = mode;
        log::info!("display: now {}", mode.label());
        Ok(())
    }

    /// Two new black scanout buffers: 10-bit (XRGB2101010) if `deep`.
    fn new_buffers(&self, size: (u32, u32), deep: bool) -> io::Result<Buffers> {
        let (b0, f0, m0) = scanout_buffer(&self.card, size, deep)?;
        match scanout_buffer(&self.card, size, deep) {
            Ok((b1, f1, m1)) => Ok(([b0, b1], [f0, f1], [m0, m1])),
            Err(e) => {
                drop(m0);
                let _ = self.card.destroy_framebuffer(f0);
                let _ = self.card.destroy_dumb_buffer(b0);
                Err(e)
            }
        }
    }

    fn destroy_buffers(&self, (buffers, fbs, maps): Buffers) {
        // Unmapped (dropped) before the buffers go.
        drop(maps);
        for (fb, db) in fbs.into_iter().zip(buffers) {
            let _ = self.card.destroy_framebuffer(fb);
            let _ = self.card.destroy_dumb_buffer(db);
        }
    }

    /// Show `bufs` (the first one, black) in `mode`, and free the old ones.
    fn install_buffers(&mut self, bufs: Buffers, mode: drm::control::Mode) -> io::Result<()> {
        if let Err(e) = self.card.set_crtc(
            self.crtc,
            Some(bufs.1[0]),
            (0, 0),
            &[self.connector],
            Some(mode),
        ) {
            self.destroy_buffers(bufs);
            return Err(e);
        }
        let (buffers, fbs, maps) = bufs;
        let old = (
            std::mem::replace(&mut self.buffers, buffers),
            std::mem::replace(&mut self.fbs, fbs),
            std::mem::replace(&mut self.maps, maps),
        );
        self.destroy_buffers(old);
        self.back = if self.present == Present::Flip { 1 } else { 0 };
        self.gpu_off_screen();
        // New and black: not stale, the caller draws everything again.
        self.dumb_stale = false;
        self.prev_damage.clear();
        self.last_flip = None;
        self.current = mode;
        Ok(())
    }

    pub(super) fn set_conn_prop(&self, name: &str, value: u64) -> io::Result<()> {
        let prop = find_prop(&self.card, self.connector, name).ok_or_else(|| {
            io::Error::other(format!("the driver has no {name} property on this output"))
        })?;
        self.card.set_property(self.connector, prop, value)
    }

    /// Playback's output in one go: the mode (`Some`: switch to it) and the
    /// HDR signal (`Some`: switch to it), in a single atomic commit so the
    /// TV resyncs once, not once for each. Without the atomic API, or if
    /// the driver refuses the commit, one after the other as before.
    /// Returns how each went.
    pub fn switch_output(
        &mut self,
        mode: Option<Mode>,
        hdr: Option<(Eotf, Mastering)>,
    ) -> (io::Result<()>, io::Result<()>) {
        let mode = mode.filter(|m| *m != self.info.mode);
        if mode.is_none() && hdr.is_none() {
            return (Ok(()), Ok(()));
        }
        if self.planes.is_some() && mode.is_some() && hdr.is_some() {
            match self.commit_output(mode, hdr) {
                Ok(()) => return (Ok(()), Ok(())),
                Err(e) => log::warn!(
                    "display: mode and HDR in one commit refused ({e}); one after the other"
                ),
            }
        }
        let m = mode.map_or(Ok(()), |m| self.set_mode(m));
        let h = hdr.map_or(Ok(()), |s| self.set_hdr(Some(s)));
        (m, h)
    }

    /// The mode and the HDR signal in one modeset (see `switch_output`):
    /// the CRTC's mode, the connector's `max bpc`, `Colorspace` and HDR
    /// metadata, and new 10-bit buffers on the primary plane.
    fn commit_output(
        &mut self,
        mode: Option<Mode>,
        hdr: Option<(Eotf, Mastering)>,
    ) -> io::Result<()> {
        use drm::control::property::Value;
        use drm::control::AtomicCommitFlags;
        self.leave_planes()?;
        let target = mode.unwrap_or(self.info.mode);
        let m = *self
            .drm_modes
            .iter()
            .find(|d| to_mode(d) == target)
            .ok_or_else(|| io::Error::other("mode not offered by the display"))?;
        let (eotf, mastering) = hdr.ok_or_else(|| io::Error::other("no HDR signal"))?;
        if !self.info.hdr_metadata {
            return Err(io::Error::other(
                "the driver can't send HDR metadata on this output",
            ));
        }
        if self.info.max_bpc.is_none_or(|(_, max)| max < 10) {
            return Err(io::Error::other("the output can't send 10 bits per colour"));
        }
        let bt2020 = enum_value(&self.card, self.connector, "Colorspace", "BT2020_RGB")
            .ok_or_else(|| {
                io::Error::other("the driver can't signal BT.2020 colours on this output")
            })?;
        let missing = |name: &str| io::Error::other(format!("no {name} property"));
        let crtc_prop =
            |name: &str| find_prop(&self.card, self.crtc, name).ok_or_else(|| missing(name));
        let conn_prop =
            |name: &str| find_prop(&self.card, self.connector, name).ok_or_else(|| missing(name));
        let (mode_id, active) = (crtc_prop("MODE_ID")?, crtc_prop("ACTIVE")?);
        let (crtc_id, bpc, colorspace, metadata) = (
            conn_prop("CRTC_ID")?,
            conn_prop("max bpc")?,
            conn_prop("Colorspace")?,
            conn_prop("HDR_OUTPUT_METADATA")?,
        );
        let (w, h) = target.size();
        let bufs = self.new_buffers((w, h), true)?;
        let blob = |data: &[u8]| -> io::Result<u64> {
            match self.card.create_property_blob(data)? {
                Value::Blob(id) => Ok(id),
                _ => unreachable!("create_property_blob makes blobs"),
            }
        };
        let mode_blob = match self.card.create_property_blob(&m) {
            Ok(Value::Blob(id)) => id,
            Ok(_) => unreachable!("create_property_blob makes blobs"),
            Err(e) => {
                self.destroy_buffers(bufs);
                return Err(e);
            }
        };
        let hdr_blob = match blob(&hdr::output_metadata(eotf, &mastering)) {
            Ok(b) => b,
            Err(e) => {
                let _ = self.card.destroy_property_blob(mode_blob);
                self.destroy_buffers(bufs);
                return Err(e);
            }
        };
        let planes = self.planes.as_ref().expect("checked by switch_output");
        let mut req = planes.request_ui_only(self.crtc, (w, h), bufs.1[0]);
        req.add_raw_property(self.crtc.into(), mode_id, mode_blob);
        req.add_raw_property(self.crtc.into(), active, 1);
        req.add_raw_property(self.connector.into(), crtc_id, u32::from(self.crtc) as u64);
        req.add_raw_property(self.connector.into(), bpc, 10);
        req.add_raw_property(self.connector.into(), colorspace, bt2020);
        req.add_raw_property(self.connector.into(), metadata, hdr_blob);
        // No HDR10+ metadata from an earlier title may ride along.
        if self.info.hdr_dynamic_metadata {
            if let Some(p) = find_prop(&self.card, self.connector, hdr10plus::PROPERTY) {
                req.add_raw_property(self.connector.into(), p, 0);
            }
        }
        let r = self
            .card
            .atomic_commit(AtomicCommitFlags::ALLOW_MODESET, req);
        // The kernel holds what it uses: the mode's blob can go either way.
        let _ = self.card.destroy_property_blob(mode_blob);
        if let Err(e) = r {
            let _ = self.card.destroy_property_blob(hdr_blob);
            self.destroy_buffers(bufs);
            return Err(e);
        }
        // What it now is: the new buffers on screen, this mode, this signal.
        let (buffers, fbs, maps) = bufs;
        let old = (
            std::mem::replace(&mut self.buffers, buffers),
            std::mem::replace(&mut self.fbs, fbs),
            std::mem::replace(&mut self.maps, maps),
        );
        self.destroy_buffers(old);
        self.back = if self.present == Present::Flip { 1 } else { 0 };
        self.gpu_off_screen();
        self.dumb_stale = false;
        self.prev_damage.clear();
        self.last_flip = None;
        self.current = m;
        self.info.mode = target;
        self.sdr_bpc = self.sdr_bpc.or(self.info.max_bpc.map(|(v, _)| v));
        if let Some(old) = self.hdr_blob.replace(hdr_blob) {
            let _ = self.card.destroy_property_blob(old);
        }
        self.forget_hdr10_plus();
        self.hdr = Some(SdrInHdr::new(eotf));
        log::info!(
            "display: now {} with an HDR signal ({eotf:?}, mastering {:.0}/{:.4} nits, MaxCLL {}, MaxFALL {}), in one modeset",
            target.label(),
            mastering.max_nits,
            mastering.min_nits,
            mastering.max_cll,
            mastering.max_fall
        );
        Ok(())
    }

    /// Switch the TV to an HDR signal for HDR video (`Some`), or back to
    /// SDR (`None`): 10 bits per colour (`max bpc`), BT.2020 colorimetry
    /// (`Colorspace`) and the content's mastering metadata in the HDR
    /// infoframe (`HDR_OUTPUT_METADATA`), with new 10-bit buffers (black,
    /// like a mode change: redraw everything). The TV resyncs.
    pub fn set_hdr(&mut self, signal: Option<(Eotf, Mastering)>) -> io::Result<()> {
        self.leave_planes()?;
        let Some((eotf, mastering)) = signal else {
            if self.hdr.is_none() {
                return Ok(());
            }
            let bufs = self.new_buffers(self.size(), false)?;
            let colorspace =
                enum_value(&self.card, self.connector, "Colorspace", "Default").unwrap_or(0);
            let mut result = self.clear_hdr10_plus();
            result = result.and(self.set_conn_prop("HDR_OUTPUT_METADATA", 0));
            result = result.and(self.set_conn_prop("Colorspace", colorspace));
            if let Some(bpc) = self.sdr_bpc.take() {
                result = result.and(self.set_conn_prop("max bpc", bpc));
            }
            if let Some(blob) = self.hdr_blob.take() {
                let _ = self.card.destroy_property_blob(blob);
            }
            self.hdr = None;
            let r = self.install_buffers(bufs, self.current);
            log::info!("display: SDR signal");
            return result.and(r);
        };
        if !self.info.hdr_metadata {
            return Err(io::Error::other(
                "the driver can't send HDR metadata on this output",
            ));
        }
        if self.info.max_bpc.is_none_or(|(_, max)| max < 10) {
            return Err(io::Error::other("the output can't send 10 bits per colour"));
        }
        let bt2020 = enum_value(&self.card, self.connector, "Colorspace", "BT2020_RGB")
            .ok_or_else(|| {
                io::Error::other("the driver can't signal BT.2020 colours on this output")
            })?;
        let bufs = self.new_buffers(self.size(), true)?;
        let blob = match self
            .card
            .create_property_blob(&hdr::output_metadata(eotf, &mastering))
        {
            Ok(drm::control::property::Value::Blob(id)) => id,
            Ok(_) => unreachable!("create_property_blob makes blobs"),
            Err(e) => {
                self.destroy_buffers(bufs);
                return Err(e);
            }
        };
        let sdr_bpc = self.sdr_bpc.or(self.info.max_bpc.map(|(v, _)| v));
        // No HDR10+ metadata from an earlier title may ride along: the new
        // signal starts without, its first frame sends its own.
        if let Err(e) = self.clear_hdr10_plus() {
            log::warn!("display: can't clear HDR10+ dynamic metadata: {e}");
        }
        let r = self
            .set_conn_prop("max bpc", 10)
            .and_then(|_| self.set_conn_prop("Colorspace", bt2020))
            .and_then(|_| self.set_conn_prop("HDR_OUTPUT_METADATA", blob));
        if let Err(e) = r {
            // Back to how it was.
            let _ = self.set_conn_prop("HDR_OUTPUT_METADATA", self.hdr_blob.unwrap_or(0));
            if self.hdr.is_none() {
                let _ = self.set_conn_prop(
                    "Colorspace",
                    enum_value(&self.card, self.connector, "Colorspace", "Default").unwrap_or(0),
                );
                if let Some(bpc) = sdr_bpc {
                    let _ = self.set_conn_prop("max bpc", bpc);
                }
            }
            let _ = self.card.destroy_property_blob(blob);
            self.destroy_buffers(bufs);
            return Err(e);
        }
        if let Some(old) = self.hdr_blob.replace(blob) {
            let _ = self.card.destroy_property_blob(old);
        }
        self.sdr_bpc = sdr_bpc;
        self.hdr = Some(SdrInHdr::new(eotf));
        self.install_buffers(bufs, self.current)?;
        log::info!(
            "display: HDR signal ({eotf:?}, mastering {:.0}/{:.4} nits, MaxCLL {}, MaxFALL {})",
            mastering.max_nits,
            mastering.min_nits,
            mastering.max_cll,
            mastering.max_fall
        );
        Ok(())
    }
}
