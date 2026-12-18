//! A test sound on one speaker (decision 0066): an audio stream of the
//! layout's channels (docs/apps/audio.md), silent but for that speaker's.
//! The system player sends it to the audio output, as any other sound.

use crate::Settings;
use matte_app::{audio, AudioEvent};
use matte_settings::speakers::Speaker;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

const RATE: u32 = 48_000;
/// How long it sounds, fading in and out.
const LENGTH: Duration = Duration::from_millis(1500);
const FADE: Duration = Duration::from_millis(40);
/// About -12 dBFS: clearly heard, never loud.
const LEVEL: f32 = 0.25;

/// The test sound asked for, then playing.
#[derive(Debug, Clone)]
pub struct Tone {
    pub speaker: Speaker,
    channels: u16,
    /// Set to stop the thread writing it.
    cancel: Arc<AtomicBool>,
}

/// `LENGTH` of a tone on channel `channel` of `channels`, interleaved:
/// low for the subwoofer, a mid tone for the rest.
pub fn samples(speaker: Speaker, channels: u16) -> Vec<i16> {
    let hz = if speaker == Speaker::Subwoofer {
        50.0
    } else {
        440.0
    };
    let channel = speaker.wav_channel(channels);
    let frames = (RATE as u128 * LENGTH.as_millis() / 1000) as usize;
    let fade = (RATE as u128 * FADE.as_millis() / 1000) as usize;
    let mut out = vec![0i16; frames * channels as usize];
    for f in 0..frames {
        let ramp = (f.min(frames - 1 - f) as f32 / fade as f32).min(1.0);
        let t = f as f32 / RATE as f32;
        let v = (t * hz * std::f32::consts::TAU).sin() * LEVEL * ramp;
        out[f * channels as usize + channel] = (v * i16::MAX as f32) as i16;
    }
    out
}

impl Settings {
    /// Play the test sound on `speaker` of the device being set up.
    pub(crate) fn tone_play(&mut self, speaker: Speaker) {
        if !self.app.has_feature(audio::FEATURE) {
            return self.flash("This version of Matte can't play a test sound", 1);
        }
        let Some(id) = self
            .speaker_setup
            .clone()
            .or_else(|| self.audio_page.clone())
        else {
            return;
        };
        let channels = self
            .store
            .get()
            .audio_device(&id)
            .speakers()
            .layout
            .stream_channels();
        self.tone_stop();
        self.tone = Some(Tone {
            speaker,
            channels,
            cancel: Arc::new(AtomicBool::new(false)),
        });
        self.app.audio_start(RATE, channels);
    }

    /// Stop the test sound, if one plays.
    pub(crate) fn tone_stop(&mut self) {
        if let Some(t) = self.tone.take() {
            t.cancel.store(true, Ordering::Relaxed);
            self.app.audio_stop();
        }
    }

    /// The stream is open: write the sound on a thread (writing waits on
    /// the player), then close it, which ends the stream.
    pub(crate) fn tone_event(&mut self, e: AudioEvent) {
        match e {
            AudioEvent::Started { path } => {
                let Some(t) = self.tone.clone() else { return };
                std::thread::Builder::new()
                    .name("test-sound".into())
                    .spawn(move || {
                        let w = audio::Writer::open(
                            &path,
                            RATE,
                            t.channels,
                            Duration::from_secs(5),
                            &t.cancel,
                        );
                        let r = w.and_then(|mut w| {
                            for chunk in samples(t.speaker, t.channels).chunks(4800) {
                                if t.cancel.load(Ordering::Relaxed) {
                                    break;
                                }
                                w.write(chunk)?;
                            }
                            Ok(())
                        });
                        if let Err(e) = r {
                            log::warn!("speakers: test sound: {e}");
                        }
                    })
                    .expect("spawn");
            }
            AudioEvent::Ended { error } => {
                self.tone = None;
                if let Some(e) = error {
                    self.flash(e, 2);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_its_channel_sounds() {
        let s = samples(Speaker::SurroundRight, 8);
        assert_eq!(s.len() % 8, 0);
        let loud: Vec<usize> = (0..8)
            .filter(|c| s.iter().skip(*c).step_by(8).any(|v| *v != 0))
            .collect();
        assert_eq!(loud, [Speaker::SurroundRight.wav_channel(8)]);
        // Fades in: no click.
        assert_eq!(s[Speaker::SurroundRight.wav_channel(8)], 0);
        let peak = s.iter().map(|v| v.unsigned_abs()).max().unwrap();
        assert!(peak <= (i16::MAX as f32 * LEVEL) as u16 + 1);
    }
}
