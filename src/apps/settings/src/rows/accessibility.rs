//! The Subtitles & accessibility page and its Subtitles page.

use super::*;

impl Settings {
    /// Subtitles & accessibility: the way to the subtitles' look, then
    /// motion.
    pub(crate) fn accessibility_rows(&self) -> (Vec<SettingRow>, Vec<RowId>) {
        let s = self.store.get();
        let mut rows = Rows::default();
        let r = rows.push(
            RowId::Page(Page::Subtitles),
            tr!("Subtitles"),
            s.subtitle_size.label(),
        );
        r.description = format!(
            "{} · {}",
            s.subtitle_colour.label(),
            s.subtitle_background.label()
        )
        .into();
        let r = rows.push(RowId::ReduceMotion, tr!("Reduce motion"), "");
        r.header = tr!("MOTION").into();
        r.kind = kind::SWITCH;
        r.on = s.reduce_motion;
        r.description = tr!("Crossfades only: no scaling or sliding.").into();
        rows.finish()
    }

    /// Subtitles & accessibility > Subtitles (decision 0050); the sample
    /// shows above Size.
    pub(crate) fn subtitle_rows(&self) -> (Vec<SettingRow>, Vec<RowId>) {
        let s = self.store.get();
        let mut rows = Rows::default();
        // The sample shows above it.
        rows.push(
            RowId::Choice(ChoiceKind::SubtitleSize),
            tr!("Size"),
            s.subtitle_size.label(),
        );
        rows.push(
            RowId::Choice(ChoiceKind::SubtitleColour),
            tr!("Text colour"),
            s.subtitle_colour.label(),
        );
        let r = rows.push(
            RowId::Choice(ChoiceKind::SubtitleBackground),
            tr!("Background"),
            s.subtitle_background.label(),
        );
        r.description = tr!("From the next title. Not disc subtitles.").into();
        let r = rows.push(
            RowId::Choice(ChoiceKind::SubtitleHdrBrightness),
            tr!("Brightness in HDR"),
            s.subtitle_hdr_brightness.label(),
        );
        r.description = tr!("Every subtitle, while the TV is in HDR.").into();
        rows.finish()
    }
}
