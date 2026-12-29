//! Music (decision 0061): a queue the shell keeps and plays with the one
//! player, on the player's screen or behind any other.
//!
//! An app asks with `PlayMusic` and is told how it goes while it runs; the
//! queue is the shell's, so the music goes on when the viewer leaves the
//! screen or the app. It ends when the queue does, when the viewer stops
//! it, or when anything else plays.
//!
//! The shell never opens a music file: tags and cover art come from the
//! player (`MediaInfo`, `PlayerEvent::Probed`).
//!
//! The queue, the tags in words, the cover art and the lyrics are modules
//! of their own.

use super::*;
use matte_ipc::app::{MusicEvent, MusicItem, MusicRequest, PlayAbout, MAX_MUSIC_ITEMS};

mod art;
mod lyrics;
mod queue;
mod tags;

pub(super) use art::*;
pub(super) use queue::*;
pub(super) use tags::*;

/// Previous goes back to the start of the piece once it played this long.
const PREVIOUS_RESTARTS_MS: u64 = 3000;
/// The music stops after this many pieces in a row that can't be played (a
/// drive that went).
const MAX_FAILURES: usize = 3;

/// The music that plays.
#[derive(Debug)]
pub(super) struct MusicSession {
    /// The run of the app that asked: told how it goes while it runs.
    owner: u64,
    pub(super) queue: Queue,
    /// Pieces in a row that couldn't be played.
    failures: usize,
    /// The id of the last `Probe`, and the place of the piece it is for.
    probing: Option<(u64, usize)>,
}

#[derive(Default)]
pub(super) struct MusicView {
    pub(super) session: Option<MusicSession>,
    /// What is on, as shown: the app's word and the file's.
    pub(super) tags: MusicTags,
    pub(super) art: Option<Art>,
    /// The picture `art` is of, or is being made of.
    art_path: Option<String>,
    probes: u64,
    /// The title the player was told to follow on with, without a gap.
    preload: Option<u64>,
    /// The lyrics of the piece on, line by line.
    pub(super) lyrics: Vec<matte_media::lyrics::Line>,
    /// They are shown in place of the cover, for each piece that has some.
    lyrics_shown: bool,
    /// The line the viewer is on in them, and since when: after a moment
    /// they follow the music again.
    lyrics_moved: Option<(usize, Instant)>,
}

impl Shell {
    /// Music plays, on the player's screen or behind another.
    pub(super) fn music_on(&self) -> bool {
        self.music.session.is_some()
    }

    /// The player's screen shows music: the queue's, or a title without
    /// pictures an app asked `play` for.
    pub(super) fn music_look(&self) -> bool {
        self.music_on()
            || (self.live.session.is_none()
                && self
                    .player
                    .info
                    .as_ref()
                    .is_some_and(|i| i.width == 0 && !i.audio_tracks.is_empty()))
    }

    /// What the player opens or plays is for someone: its screen is up, or
    /// it is music, which needs none.
    pub(super) fn title_wanted(&self) -> bool {
        self.nav.screen == Screen::Player || self.music_on()
    }

    /// `PlayMusic` from the app on top.
    pub(super) fn play_music(&mut self, owner: u64, mut req: MusicRequest) {
        if self.player.state.is_some() {
            self.stop_playback();
        }
        if req.items.len() > MAX_MUSIC_ITEMS {
            log::warn!(
                "music: {} pieces asked for, {MAX_MUSIC_ITEMS} kept",
                req.items.len()
            );
            req.items.truncate(MAX_MUSIC_ITEMS);
        }
        if req.items.is_empty() {
            return self.music_news(owner, ended(Some(tr!("Nothing to play"))));
        }
        log::info!("music: {} pieces, from {}", req.items.len(), req.start);
        self.music.session = Some(MusicSession {
            owner,
            queue: Queue::new(req.items, req.start),
            failures: 0,
            probing: None,
        });
        if self.music_open(req.start_ms) {
            self.nav.open_player();
            self.music_probe();
        }
    }

    /// Open the queue's piece. Whether it could.
    fn music_open(&mut self, start_ms: u64) -> bool {
        let Some(item) = self
            .music
            .session
            .as_ref()
            .and_then(|s| s.queue.item())
            .cloned()
        else {
            return false;
        };
        let url = player_url(&item.url);
        if !self.begin_title(
            PlayerInput::container(url, item.headers),
            start_ms,
            NowPlaying::default(),
        ) {
            self.music_over(Some(tr!("The player service isn't running")));
            return false;
        }
        self.music_show(&MusicTags::default());
        // The app's picture now; the file's own once it has opened. The
        // last piece's stays until then: an album has one.
        if item.cover.is_some() {
            self.music_art(item.cover);
        }
        true
    }

    /// Say what is on: the app's word, and the file's (`file`).
    fn music_show(&mut self, file: &MusicTags) {
        let Some(item) = self.music.session.as_ref().and_then(|s| s.queue.item()) else {
            return;
        };
        self.music_tags(merged(&item.tags, file));
        self.music_words();
    }

    /// The piece on is this.
    fn music_tags(&mut self, tags: MusicTags) {
        if tags.lyrics != self.music.tags.lyrics {
            self.music.lyrics = matte_media::lyrics::parse(&tags.lyrics);
            self.music.lyrics_moved = None;
        }
        self.music.tags = tags;
    }

    /// Put what the queue's piece is into words.
    fn music_words(&mut self) {
        let Some(item) = self.music.session.as_ref().and_then(|s| s.queue.item()) else {
            return;
        };
        let tags = &self.music.tags;
        let title = name(tags, &item.url);
        self.player.now = Some(NowPlaying {
            subtitle: byline(tags),
            about: Some(about(tags, &title)),
            title,
            ..Default::default()
        });
    }

    /// Have what isn't known of the piece looked up, as far as the viewer's
    /// settings let (the player reads them).
    fn music_look_up(&mut self, info: &MediaInfo) {
        self.services.player(PlayerCommand::LookUp {
            id: self.player.title,
            uri: info.uri.clone(),
            tags: self.music.tags.clone(),
            has_cover: self.music.art_path.is_some(),
            duration_ms: info.duration_ms,
        });
    }

    /// Look again for what isn't known of the piece on: the viewer just let
    /// it be looked up, or plays it again.
    pub(super) fn music_look_again(&mut self) {
        if !self.music_look() {
            return;
        }
        if let Some(info) = self.player.info.clone() {
            self.music_look_up(&info);
        }
    }

    /// Something was found of title `id`: it fills in what wasn't known.
    pub(super) fn music_looked_up(&mut self, id: u64, found: MusicTags, cover: Option<String>) {
        if id != self.player.title || !self.music_look() {
            return;
        }
        self.music_tags(merged(&self.music.tags, &found));
        if let Some(s) = self.music.session.as_mut() {
            let i = s.queue.index();
            if let Some(item) = s.queue.items.get_mut(i) {
                // For the queue's list, and when it plays again.
                item.tags = MusicTags {
                    lyrics: std::mem::take(&mut item.tags.lyrics),
                    ..self.music.tags.clone()
                };
                item.cover = item.cover.take().or_else(|| cover.clone());
            }
            self.music_words();
        } else if let Some(now) = self.player.now.as_mut() {
            let a = about(&self.music.tags, &now.title);
            // Unless the app said what it is.
            if now
                .about
                .as_ref()
                .is_none_or(|o| o.poster.is_none() && o.overview.is_empty())
                && !a.credits.is_empty()
            {
                now.about = Some(a);
            }
        }
        if cover.is_some() && self.music.art_path.is_none() {
            self.music_art(cover);
        }
    }

    /// A title opened: whether it is kept. Music's tags and cover come
    /// with it.
    pub(super) fn music_opened(&mut self, info: &MediaInfo) -> bool {
        if !self.music_on() {
            // An app's `play` of a file without pictures: its words, the
            // file's where it gave none.
            if info.width == 0 && self.live.session.is_none() {
                if let Some(now) = self.player.now.as_mut() {
                    let a = about(&info.tags, &now.title);
                    if now.about.is_none() && !a.credits.is_empty() {
                        now.about = Some(a);
                    }
                }
                if self.player.now.is_some() {
                    self.music_tags(info.tags.clone());
                    self.music_art(info.cover.clone());
                    self.music_look_up(info);
                }
            }
            return true;
        }
        if info.width > 0 {
            self.music_failed(tr!("This isn't music"));
            return false;
        }
        if let Some(s) = self.music.session.as_mut() {
            s.failures = 0;
            let i = s.queue.index();
            if let Some(item) = s.queue.items.get_mut(i) {
                item.duration_ms = info.duration_ms;
            }
        }
        self.music_show(&info.tags);
        let own = self
            .music
            .session
            .as_ref()
            .and_then(|s| s.queue.item())
            .and_then(|i| i.cover.clone());
        self.music_art(own.or_else(|| info.cover.clone()));
        self.music_look_up(info);
        true
    }

    /// Tell the player what follows the piece on, for no gap between them.
    pub(super) fn music_preload(&mut self) {
        let Some(s) = &self.music.session else { return };
        let mut after = s.queue.clone();
        let input = after
            .ended()
            .then(|| after.item())
            .flatten()
            .map(|i| PlayerInput::container(player_url(&i.url), i.headers.clone()));
        let title = self.player.title.wrapping_add(1).max(1);
        self.music.preload = input.is_some().then_some(title);
        self.services
            .player(PlayerCommand::Preload { input, title });
    }

    /// A title is being opened: nothing follows the one before.
    pub(super) fn music_no_preload(&mut self) {
        self.music.preload = None;
    }

    /// What followed without a gap is heard now.
    pub(super) fn music_followed(&mut self, info: MediaInfo, title: u64) {
        // Of a piece already left: another was asked for since.
        if self.music.preload != Some(title) || !self.music_on() {
            return;
        }
        self.player.title = title;
        self.player.position_ms = 0;
        self.player.seeking.reset();
        if let Some(s) = self.music.session.as_mut() {
            s.queue.ended();
        }
        self.music_opened(&info);
        self.player.info = Some(info);
        self.music_preload();
    }

    /// An album playing, its screen up (headless renders): its third piece,
    /// with `cover`.
    pub fn music_demo(&mut self, cover: Option<String>) {
        let album = [
            ("Harbour Lights", 214),
            ("Salt and Wire", 187),
            ("The Long Way to Copper Coast", 341),
            ("Undertow", 256),
            ("Slack Water", 302),
        ];
        let items = album
            .iter()
            .enumerate()
            .map(|(i, (title, secs))| MusicItem {
                url: format!("file:///run/media/sda1/Copper%20Coast/{}.flac", i + 1),
                tags: MusicTags {
                    title: title.to_string(),
                    artists: vec!["Mara Quist".into(), "The Breakwaters".into()],
                    ..Default::default()
                },
                cover: cover.clone(),
                duration_ms: secs * 1000,
                ..Default::default()
            })
            .collect();
        self.music.session = Some(MusicSession {
            owner: 0,
            queue: Queue::new(items, 2),
            failures: 0,
            probing: None,
        });
        let info = MediaInfo {
            uri: "file:///run/media/sda1/Copper Coast/3.flac".into(),
            title: String::new(),
            duration_ms: 341_000,
            width: 0,
            height: 0,
            frame_rate_num: 0,
            frame_rate_den: 1,
            dynamic_range: DynamicRange::Sdr,
            mastering: None,
            dolby_vision: None,
            audio_tracks: vec![Track {
                index: 0,
                codec: "flac".into(),
                language: None,
                channels: Some(2),
                title: None,
                default: true,
                forced: false,
                hearing_impaired: false,
                bitmap: false,
            }],
            subtitle_tracks: vec![],
            decoder: String::new(),
            tags: MusicTags {
                album: "Copper Coast".into(),
                album_artist: "Mara Quist".into(),
                track: Some(3),
                track_total: Some(5),
                date: "2024-09-13".into(),
                genres: vec!["Folk".into(), "Ambient".into()],
                composer: "M. Quist".into(),
                label: "Tideline Records".into(),
                isrc: "SEX012400003".into(),
                track_gain: "-6.21 dB".into(),
                lyrics: "[00:71.00] We left before the harbour lights\n[01:19.50] The radio was on, the windows down\n[01:28.00] And every mile of wire along the water was humming like a string we hadn't learned to play\n[01:35.20] It's the long way to Copper Coast\n[01:43.00] The long way, the long way round\n[01:51.00] And I'd take it again".into(),
                other: vec![("ENCODER".into(), "reference libFLAC 1.4.3".into())],
                ..Default::default()
            },
            cover: None,
            sample_rate: 96_000,
            sample_bits: 24,
        };
        self.music_opened(&info);
        self.player.info = Some(info);
        self.player.tracks = (Some(0), None);
        self.player.state = Some(PlaybackState::Playing);
        self.player.position_ms = 97_000;
        self.player.stats = Some(PlaybackStats {
            container: "raw FLAC".into(),
            bitrate_kbps: Some(2874),
            clock: "sound".into(),
            audio: Some(AudioStats {
                codec: "flac".into(),
                channels: 2,
                layout: "stereo".into(),
                sample_rate: 96_000,
                output_channels: 2,
                output_rate: 96_000,
                output_format: "S32".into(),
                device: Some("hw:0,3".into()),
                device_delay_ms: 170,
                ..Default::default()
            }),
            ..Default::default()
        });
        self.nav.open_player();
        self.sync();
    }

    /// The cover is in (headless renders wait for it).
    pub fn music_art_ready(&self) -> bool {
        self.music.art.is_some()
    }

    /// Ask for the tags of the next piece of the queue that has no title
    /// yet, one at a time: the queue's list fills in.
    fn music_probe(&mut self) {
        let Some(s) = self.music.session.as_mut() else {
            return;
        };
        let from = s.probing.take().map_or(0, |(_, i)| i + 1);
        let next = (from..s.queue.items.len()).find(|&i| {
            let item = &s.queue.items[i];
            item.tags.title.is_empty() && matte_app::uri::file_path(&item.url).is_some()
        });
        let Some(i) = next else { return };
        self.music.probes += 1;
        let id = self.music.probes;
        s.probing = Some((id, i));
        let uri = player_url(&s.queue.items[i].url);
        self.services.player(PlayerCommand::Probe { id, uri });
    }

    /// The answer to `music_probe`.
    pub(super) fn music_probed(&mut self, id: u64, tags: MusicTags, duration_ms: u64) {
        let Some(s) = self.music.session.as_mut() else {
            return;
        };
        let Some((_, i)) = s.probing.filter(|p| p.0 == id) else {
            return;
        };
        if let Some(item) = s.queue.items.get_mut(i) {
            item.tags = merged(&item.tags, &tags);
            // Lyrics come again when it plays: 2000 pieces' aren't kept.
            item.tags.lyrics = String::new();
            if duration_ms > 0 {
                item.duration_ms = duration_ms;
            }
        }
        self.music_probe();
    }

    /// The piece played to its end.
    pub(super) fn music_ended(&mut self) {
        let more = self.music.session.as_mut().is_some_and(|s| s.queue.ended());
        if more {
            self.music_open(0);
        } else {
            self.stop_playback();
        }
    }

    /// The piece can't be played: the next one, unless none can.
    pub(super) fn music_failed(&mut self, message: String) {
        let Some(s) = self.music.session.as_mut() else {
            return;
        };
        s.failures += 1;
        let on = s.failures < MAX_FAILURES.min(s.queue.items.len()) && s.queue.next();
        self.toast(message.clone(), 2);
        if on {
            self.music_open(0);
        } else {
            self.player.error = Some(message);
            self.stop_playback();
        }
    }

    /// Next (1) or Previous (-1).
    pub(super) fn music_skip(&mut self, d: i32) {
        let restart = d < 0 && self.player.position_ms > PREVIOUS_RESTARTS_MS;
        let Some(s) = self.music.session.as_mut() else {
            return;
        };
        let moved = if d > 0 {
            s.queue.next()
        } else {
            !restart && s.queue.previous()
        };
        if moved {
            self.music_open(0);
        } else if d < 0 {
            self.seek_to(0);
        }
    }

    /// OK on the queue's `n`th row.
    pub(super) fn music_jump(&mut self, n: usize) {
        if self.music.session.as_mut().is_some_and(|s| s.queue.jump(n)) {
            self.music_open(0);
        }
    }

    pub(super) fn music_shuffle(&mut self) {
        if let Some(s) = self.music.session.as_mut() {
            let on = !s.queue.shuffle;
            s.queue
                .set_shuffle(on, matte_media::video::mono_ns().unsigned_abs());
            self.music_preload();
        }
    }

    pub(super) fn music_repeat(&mut self) {
        if let Some(s) = self.music.session.as_mut() {
            s.queue.repeat = match s.queue.repeat {
                Repeat::Off => Repeat::All,
                Repeat::All => Repeat::One,
                Repeat::One => Repeat::Off,
            };
            self.music_preload();
        }
    }

    /// The music is over: its app hears it.
    pub(super) fn music_over(&mut self, error: Option<String>) {
        self.music.art_path = None;
        self.music.art = None;
        if let Some(s) = self.music.session.take() {
            log::info!("music: over");
            self.music_news(s.owner, ended(error));
        }
    }

    /// Where the piece on is, for the app that asked.
    pub(super) fn music_progress(&mut self, position_ms: u64, duration_ms: u64, paused: bool) {
        if let Some(s) = &self.music.session {
            let news = MusicEvent::Progress {
                index: s.queue.index(),
                position_ms,
                duration_ms,
                paused,
            };
            self.music_news(s.owner, news);
        }
    }

    fn music_news(&self, owner: u64, news: MusicEvent) {
        if let Some(r) = self.running(owner) {
            r.send(&AppEvent::Music(news));
        }
    }

    /// `volume` goes (pulled out, or its disc is being ejected): the music
    /// from it stops.
    pub(super) fn music_volume_gone(&mut self, volume: &Volume) {
        let Some(item) = self.music.session.as_ref().and_then(|s| s.queue.item()) else {
            return;
        };
        let from_it = match &volume.state {
            VolumeState::Mounted { path, .. } => {
                matte_app::uri::file_path(&item.url).is_some_and(|f| f.starts_with(path))
            }
            VolumeState::AudioCd { device } => matte_cdda::Location::parse(&item.url)
                .is_some_and(|l| l.device == std::path::Path::new(device)),
            _ => false,
        };
        if from_it {
            self.stop_playback();
        }
    }
}

fn ended(error: Option<String>) -> MusicEvent {
    MusicEvent::Ended { error }
}

/// A file URI is escaped (`%20`); the player opens the path as it is.
pub(super) fn player_url(url: &str) -> String {
    match matte_app::uri::file_path(url) {
        Some(path) => format!("file://{}", path.display()),
        None => url.to_string(),
    }
}
