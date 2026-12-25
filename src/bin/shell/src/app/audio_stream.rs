//! An app's own sound (decision 0041, docs/apps/api/audio.md): the system
//! player reads it from a pipe, without the player screen, while the app
//! stays on screen.
//!
//! The shell makes the pipe in its run folder, opens the player on it as a
//! sound-only custom input (a WAV header, then S16LE samples) and tells the
//! app where it is. The stream belongs to the app on top: it ends when that
//! app stops it, closes the pipe, leaves the top (Back, Home, another app)
//! or when anything else plays.

use super::*;
use std::path::PathBuf;
use matte_ipc::app::{AudioEvent, AudioRequest};

/// The stream that plays, if any.
#[derive(Debug)]
pub(super) struct AudioStream {
    /// The app's run.
    pub(super) generation: u64,
    /// The player's title id for it.
    pub(super) title: u64,
    /// Its pipe.
    pub(super) path: PathBuf,
    /// The app asked to hold it.
    pub(super) paused: bool,
    /// The player said it can play (`DisplayPlan`).
    pub(super) opened: bool,
}

/// The player's input for a stream read from `path`.
pub(super) fn stream_input(path: &std::path::Path) -> PlayerInput {
    PlayerInput::Custom(CustomInput {
        live: true,
        audio: vec![AudioSpec {
            source: SourceSpec {
                format: Some("wav".into()),
                ..SourceSpec::new(path.to_string_lossy())
            },
            language: None,
            title: None,
            default: true,
        }],
        ..Default::default()
    })
}

/// Make the pipe at `path` (anything there before goes), for the shell's
/// user only.
pub(super) fn make_pipe(path: &std::path::Path) -> std::io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let _ = std::fs::remove_file(path);
    let c = std::ffi::CString::new(path.as_os_str().as_bytes())
        .map_err(|_| std::io::Error::other("a NUL in the path"))?;
    if unsafe { libc::mkfifo(c.as_ptr(), 0o600) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

/// Whether `ev` is the end of the app's stream `title`, and the error it
/// ended with. The player may still tell of the stream before it, which a
/// skip replaced: it ended (only one that `opened` can) or failed, and
/// that isn't the end of this one.
pub(super) fn stream_over(ev: &PlayerEvent, title: u64, opened: bool) -> Option<Option<String>> {
    match ev {
        PlayerEvent::State {
            state: PlaybackState::Ended,
        } if opened => Some(None),
        PlayerEvent::Error {
            message, title: t, ..
        } if *t == title || *t == 0 => Some(Some(message.clone())),
        _ => None,
    }
}

impl Shell {
    /// What an app asks of its audio stream.
    pub(super) fn app_audio(&mut self, generation: u64, top: bool, req: AudioRequest) {
        let mine = self
            .app_audio
            .as_ref()
            .is_some_and(|a| a.generation == generation);
        match req {
            AudioRequest::Start { rate, channels } => {
                self.audio_start(generation, top, rate, channels)
            }
            AudioRequest::Pause if mine => {
                if let Some(a) = self.app_audio.as_mut() {
                    a.paused = true;
                }
                self.services.player(PlayerCommand::Pause);
            }
            AudioRequest::Resume if mine => {
                let opened = self.app_audio.as_mut().map(|a| {
                    a.paused = false;
                    a.opened
                });
                if opened == Some(true) {
                    self.services.player(PlayerCommand::Play);
                }
            }
            AudioRequest::Stop if mine => self.audio_stop(None),
            AudioRequest::Pause | AudioRequest::Resume | AudioRequest::Stop => {}
        }
    }

    fn audio_refused(&mut self, generation: u64, why: String) {
        log::info!("audio: refused: {why}");
        if let Some(r) = self.running(generation) {
            r.send(&AppEvent::Audio(AudioEvent::Ended {
                error: Some(why.to_string()),
            }));
        }
    }

    fn audio_start(&mut self, generation: u64, top: bool, rate: u32, channels: u16) {
        if !top {
            return self.audio_refused(generation, tr!("Only the app on screen can play sound"));
        }
        if !(8_000..=192_000).contains(&rate) || !(1..=8).contains(&channels) {
            return self.audio_refused(generation, tr!("This sound format can't be played"));
        }
        if self.nav.screen == Screen::Player {
            return self.audio_refused(generation, tr!("Something else is playing"));
        }
        if self.app_audio.is_some() {
            self.audio_stop(None);
        }
        // One player: the music gives it up.
        if self.music_on() {
            self.stop_playback();
        }
        if !self.player.connected && !self.try_player() {
            return self.audio_refused(generation, tr!("The player service isn't running"));
        }
        self.player.title = self.player.title.wrapping_add(1).max(1);
        let title = self.player.title;
        let path = matte_ipc::run_dir().join(format!("audio-{generation}-{title}.wav"));
        if let Err(e) = make_pipe(&path) {
            log::warn!("audio: can't make {}: {e}", path.display());
            return self.audio_refused(generation, tr!("The sound couldn't start"));
        }
        log::info!("audio: a stream for app run {generation}, {rate} Hz, {channels} channels");
        self.services.player(PlayerCommand::Open {
            input: stream_input(&path),
            start_ms: 0,
            title,
            muted: false,
        });
        if let Some(r) = self.running(generation) {
            r.send(&AppEvent::Audio(AudioEvent::Started {
                path: path.to_string_lossy().into_owned(),
            }));
        }
        self.app_audio = Some(AudioStream {
            generation,
            title,
            path,
            paused: false,
            opened: false,
        });
    }

    /// End the stream, telling its app why (`error`) if it is still there.
    pub(super) fn audio_stop(&mut self, error: Option<String>) {
        let Some(a) = self.app_audio.take() else {
            return;
        };
        log::info!("audio: the stream of app run {} ends", a.generation);
        self.services.player(PlayerCommand::Stop);
        let _ = std::fs::remove_file(&a.path);
        if let Some(r) = self.running(a.generation) {
            r.send(&AppEvent::Audio(AudioEvent::Ended { error }));
        }
    }

    /// The apps on screen changed: a stream whose app isn't on top ends.
    pub(super) fn audio_follow_top(&mut self) {
        let top = self.apps.running.last().map(|r| r.generation);
        if self
            .app_audio
            .as_ref()
            .is_some_and(|a| Some(a.generation) != top)
        {
            self.audio_stop(None);
        }
    }

    /// The player's news while a stream plays (and nothing else does):
    /// whether it was the stream's.
    pub(super) fn audio_player_event(&mut self, ev: &PlayerEvent) -> bool {
        // Video stops the stream before it opens (`start_playback`): while
        // there is one, the player's news is its own.
        let Some(a) = self.app_audio.as_mut() else {
            return false;
        };
        match ev {
            PlayerEvent::DisplayPlan { title, .. } if *title == a.title => {
                // No display to switch for sound: it plays at once.
                a.opened = true;
                if !a.paused {
                    self.services.player(PlayerCommand::Play);
                }
            }
            _ => match stream_over(ev, a.title, a.opened) {
                Some(None) => self.audio_stop(None),
                Some(Some(message)) => {
                    log::warn!("audio: {message}");
                    self.audio_stop(Some(message));
                }
                None => {}
            },
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stream_is_a_sound_only_wav_input() {
        let PlayerInput::Custom(c) = stream_input(std::path::Path::new("/run/matte/a.wav")) else {
            panic!("custom");
        };
        assert!(c.video.is_none());
        assert!(c.live);
        assert_eq!(c.audio.len(), 1);
        assert_eq!(c.audio[0].source.uri, "/run/matte/a.wav");
        assert_eq!(c.audio[0].source.format.as_deref(), Some("wav"));
    }

    #[test]
    fn the_stream_before_doesnt_end_this_one() {
        let ended = PlayerEvent::State {
            state: PlaybackState::Ended,
        };
        let failed = |title| PlayerEvent::Error {
            message: "no".into(),
            plain: None,
            title,
        };
        let no = Some(Some("no".to_string()));
        // Stream 7, which the player is still opening: 6 ended or failed.
        assert_eq!(stream_over(&ended, 7, false), None);
        assert_eq!(stream_over(&failed(6), 7, false), None);
        assert_eq!(stream_over(&failed(6), 7, true), None);
        // Its own ends.
        assert_eq!(stream_over(&failed(7), 7, false), no);
        assert_eq!(stream_over(&failed(0), 7, true), no);
        assert_eq!(stream_over(&ended, 7, true), Some(None));
        // Any other state is no end.
        let idle = PlayerEvent::State {
            state: PlaybackState::Idle,
        };
        assert_eq!(stream_over(&idle, 7, true), None);
    }

    #[test]
    fn a_pipe_is_made_in_place_of_what_was_there() {
        let dir = std::env::temp_dir().join(format!("matte-shell-audio-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s.wav");
        std::fs::write(&path, b"old").unwrap();
        make_pipe(&path).unwrap();
        use std::os::unix::fs::FileTypeExt;
        assert!(std::fs::metadata(&path).unwrap().file_type().is_fifo());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
