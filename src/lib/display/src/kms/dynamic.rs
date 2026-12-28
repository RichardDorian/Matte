//! HDR10+ dynamic metadata: what the frame going on screen carries, sent
//! with it and only when it changes.

use super::{find_prop, KmsDisplay};
use crate::hdr;
use drm::control::{property, Device as ControlDevice};
use std::io;

/// What the frame on screen should carry (`want`, its ST 2094-40 T.35
/// payload), what the TV was last sent, and the blobs for each (the pending
/// one is made for the next commit and becomes the sent one when it lands).
#[derive(Default)]
pub(super) struct Dynamic {
    want: Option<Vec<u8>>,
    sent: Option<Vec<u8>>,
    blob: Option<u64>,
    pending: Option<u64>,
}

impl KmsDisplay {
    /// The HDR10+ dynamic metadata the frame going on screen carries
    /// (its ST 2094-40 T.35 payload), or None for none. It reaches the
    /// TV with that frame: in the same atomic commit where the frame is
    /// shown by one, just before the flip on the others. Metadata the TV
    /// already has is not sent again (it changes by scene, not by
    /// frame), and a payload that isn't an ST 2094-40 T.35 payload is
    /// ignored. Without a driver that offers `HDR_DYNAMIC_METADATA` this
    /// does nothing: HDR10+ plays as HDR10 (the playback says so before
    /// it starts).
    pub fn set_hdr10_plus(&mut self, payload: Option<&[u8]>) {
        if !self.info.hdr_dynamic_metadata {
            return;
        }
        let want = match payload {
            Some(p) if hdr::hdr10_plus_payload_ok(p) => Some(p.to_vec()),
            Some(p) => {
                log::warn!(
                    "display: ignoring {} bytes that aren't HDR10+ dynamic metadata",
                    p.len()
                );
                return;
            }
            None => None,
        };
        if want != self.dynamic.want {
            // A pending blob was made for the old payload.
            self.drop_blob(self.dynamic.pending);
            self.dynamic.pending = None;
            self.dynamic.want = want;
        }
    }

    fn drop_blob(&self, blob: Option<u64>) {
        if let Some(b) = blob {
            let _ = self.card.destroy_property_blob(b);
        }
    }

    /// The property and its value for the next commit; None when the TV has
    /// what the frame carries. The blob is made once and kept until the
    /// commit carrying it lands.
    pub(super) fn hdr10_plus_due(&mut self) -> Option<(property::Handle, u64)> {
        if !self.info.hdr_dynamic_metadata || self.dynamic.want == self.dynamic.sent {
            return None;
        }
        let prop = find_prop(&self.card, self.connector, hdr::DYNAMIC_METADATA_PROPERTY)?;
        let Some(want) = &self.dynamic.want else {
            return Some((prop, 0));
        };
        if self.dynamic.pending.is_none() {
            match self.card.create_property_blob(want.as_slice()) {
                Ok(property::Value::Blob(id)) => self.dynamic.pending = Some(id),
                Ok(_) => unreachable!("create_property_blob makes blobs"),
                Err(e) => {
                    self.hdr10_plus_refused(&e);
                    return None;
                }
            }
        }
        self.dynamic.pending.map(|b| (prop, b))
    }

    /// The commit carrying it landed: it is what the TV has.
    pub(super) fn hdr10_plus_committed(&mut self) {
        self.dynamic.sent = self.dynamic.want.clone();
        let old = std::mem::replace(&mut self.dynamic.blob, self.dynamic.pending.take());
        self.drop_blob(old);
    }

    /// A driver that refuses it is not argued with frame after frame: this
    /// payload is given up (the next different one is tried again), so the
    /// picture never wedges on its metadata.
    pub(super) fn hdr10_plus_refused(&mut self, e: &io::Error) {
        log::warn!("display: the driver refused HDR10+ dynamic metadata: {e}; the frame goes without it");
        self.drop_blob(self.dynamic.pending);
        self.dynamic.pending = None;
        self.dynamic.sent = self.dynamic.want.clone();
    }

    /// Send it now, before a frame no atomic commit shows: a legacy
    /// property set, like `set_hdr`'s. Only when it changed.
    pub(super) fn apply_hdr10_plus(&mut self) {
        let Some((prop, blob)) = self.hdr10_plus_due() else {
            return;
        };
        match self.card.set_property(self.connector, prop, blob) {
            Ok(()) => self.hdr10_plus_committed(),
            Err(e) => self.hdr10_plus_refused(&e),
        }
    }

    /// No HDR10+ metadata any more, or yet: the signal changes. The next
    /// HDR10+ frame sends its own again.
    pub(super) fn clear_hdr10_plus(&mut self) -> io::Result<()> {
        if !self.info.hdr_dynamic_metadata {
            return Ok(());
        }
        let r = self.set_conn_prop(hdr::DYNAMIC_METADATA_PROPERTY, 0);
        self.forget_hdr10_plus();
        r
    }

    /// The same, a commit having cleared the property.
    pub(super) fn forget_hdr10_plus(&mut self) {
        let old = std::mem::take(&mut self.dynamic);
        self.drop_blob(old.pending);
        self.drop_blob(old.blob);
    }
}
