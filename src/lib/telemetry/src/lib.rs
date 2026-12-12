//! Usage reports (issue #94, decision 0055).
//!
//! - **The count of boxes**: once every `every_hours`, a random id made on
//!   the box (`/data/telemetry/id`, never derived from the hardware), the
//!   system's version, the CPU architecture and the board's model. Always, when the policy has an
//!   endpoint: it is how many boxes run the system is known.
//! - **Playback reports**, only with Settings' *Share playback data* on:
//!   the player keeps a record of each video it opens (formats, decoder,
//!   whether it played), sent with the next count. Never a title, a file
//!   name, a URL or a server. Turned off, the records kept are deleted
//!   and none are made.
//!
//! Without an endpoint in policy/telemetry.toml nothing is sent or kept.
//! The records wait in `/data/telemetry/playback.jsonl` (at most
//! `max_playback_records`); what was sent last is in `last.json`, for
//! Settings to show.

use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use matte_policy::TelemetryPolicy;

/// Reports are sent once the clock says at least this (2026-01-01): an
/// unset clock would date them in 1970.
const CLOCK_SET: u64 = 1_767_225_600;
/// After a failed send (no network, the server down), the next try.
const RETRY: Duration = Duration::from_secs(3600);

fn dir() -> PathBuf {
    matte_settings::data_dir().join("telemetry")
}

/// One video opened, as reported (no title, file, URL or server).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlaybackRecord {
    /// "hevc", "h264"; empty without video.
    pub video_codec: String,
    pub width: u32,
    pub height: u32,
    /// Frames per second, rounded to 3 decimals (23.976).
    pub fps: f64,
    /// "sdr", "hdr10", "hlg".
    pub dynamic_range: String,
    /// Decoded on the GPU (else the CPU).
    pub hardware_decode: bool,
    /// The audio track's codec and channels, if any.
    pub audio_codec: Option<String>,
    pub audio_channels: Option<u32>,
    /// "opened", or "failed" (it couldn't be played).
    pub outcome: String,
    /// What failed, in a word ("decoder", "format", "network"), if it did.
    pub failure: Option<String>,
}

/// What is sent: the count, and the playback records kept since.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Report {
    pub id: String,
    pub version: String,
    pub board: String,
    /// Seconds since 1970, rounded down to the hour.
    pub hour: u64,
    pub playback: Vec<PlaybackRecord>,
}

/// The box's id: made once, at random, kept in `dir/id`.
pub fn box_id(dir: &Path) -> std::io::Result<String> {
    let path = dir.join("id");
    if let Ok(s) = std::fs::read_to_string(&path) {
        let s = s.trim();
        if s.len() == 32 && s.chars().all(|c| c.is_ascii_hexdigit()) {
            return Ok(s.to_string());
        }
    }
    let mut b = [0u8; 16];
    let n = unsafe { libc::getrandom(b.as_mut_ptr().cast(), b.len(), 0) };
    if n != b.len() as isize {
        return Err(std::io::Error::last_os_error());
    }
    let id: String = b.iter().map(|x| format!("{x:02x}")).collect();
    std::fs::create_dir_all(dir)?;
    std::fs::write(&path, &id)?;
    Ok(id)
}

/// Keep a playback record for the next report, if the viewer shares them
/// and the policy has somewhere to send them. Called by the player.
pub fn record_playback(r: &PlaybackRecord) {
    let Ok(policy) = TelemetryPolicy::load() else {
        return;
    };
    if policy.endpoint.is_empty() || !matte_settings::Reader::new().get().share_playback_data {
        return;
    }
    if let Err(e) = append(&dir(), r, policy.max_playback_records) {
        log::warn!("telemetry: can't keep a playback record: {e}");
    }
}

fn append(dir: &Path, r: &PlaybackRecord, max: usize) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join("playback.jsonl");
    let mut kept = read_records(&path);
    kept.push(r.clone());
    if kept.len() > max {
        let extra = kept.len() - max;
        kept.drain(..extra);
    }
    let mut text = String::new();
    for k in &kept {
        text.push_str(&serde_json::to_string(k).unwrap_or_default());
        text.push('\n');
    }
    let tmp = path.with_extension("new");
    std::fs::File::create(&tmp)?.write_all(text.as_bytes())?;
    std::fs::rename(tmp, path)
}

fn read_records(path: &Path) -> Vec<PlaybackRecord> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

/// When the last report went (seconds since 1970), from `dir/last.json`.
fn last_sent(dir: &Path) -> Option<u64> {
    let t = std::fs::read_to_string(dir.join("last.json")).ok()?;
    serde_json::from_str::<Report>(&t).ok().map(|r| r.hour)
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// The report due now, its playback records taken from what is kept (or
/// none: the viewer doesn't share them, and what was kept goes).
pub fn report(
    dir: &Path,
    version: &str,
    board: &str,
    share: bool,
    now: u64,
) -> std::io::Result<Report> {
    let path = dir.join("playback.jsonl");
    let playback = if share {
        read_records(&path)
    } else {
        let _ = std::fs::remove_file(&path);
        Vec::new()
    };
    Ok(Report {
        id: box_id(dir)?,
        version: version.into(),
        board: board.into(),
        hour: now / 3600 * 3600,
        playback,
    })
}

/// How long until the next report is due (zero: now).
pub fn due_in(last: Option<u64>, every_hours: u32, now: u64) -> Duration {
    let every = every_hours.max(1) as u64 * 3600;
    match last {
        Some(l) if now >= l && now - l < every => Duration::from_secs(every - (now - l)),
        _ => Duration::ZERO,
    }
}

/// The system's version, and what it runs on: the CPU architecture and,
/// on boards with a device tree, its model ("Raspberry Pi 5 Model B").
/// A model, never a serial number.
fn version_and_board() -> (String, String) {
    let model = std::fs::read_to_string("/proc/device-tree/model")
        .ok()
        .map(|m| m.trim_end_matches('\0').trim().to_string())
        .filter(|m| !m.is_empty());
    let board = match model {
        Some(m) => format!("{} {m}", std::env::consts::ARCH),
        None => std::env::consts::ARCH.to_string(),
    };
    (env!("CARGO_PKG_VERSION").to_string(), board)
}

/// Send the reports, forever (netd runs it on a thread of its own): one
/// when due, then sleep until the next is.
pub fn run() {
    let policy = match TelemetryPolicy::load() {
        Ok(p) => p,
        Err(e) => {
            log::warn!("telemetry: {e}; nothing is sent");
            return;
        }
    };
    if policy.endpoint.is_empty() {
        log::info!("telemetry: no endpoint in the policy; nothing is sent");
        let _ = std::fs::remove_file(dir().join("playback.jsonl"));
        return;
    }
    if !policy.endpoint.starts_with("https://") {
        log::error!("telemetry: the endpoint must be https; nothing is sent");
        return;
    }
    let (version, board) = version_and_board();
    let client = matte_http::Client::new(Duration::from_secs(10), Duration::from_secs(20));
    loop {
        let now = now();
        if now < CLOCK_SET {
            std::thread::sleep(Duration::from_secs(60));
            continue;
        }
        let wait = due_in(last_sent(&dir()), policy.every_hours, now);
        if !wait.is_zero() {
            std::thread::sleep(wait);
            continue;
        }
        let share = matte_settings::Reader::new().get().share_playback_data;
        let sent = report(&dir(), &version, &board, share, now).and_then(|r| {
            let json = serde_json::to_string(&r).unwrap_or_default();
            client
                .post(&policy.endpoint, &Vec::new(), &json, 64 << 10)
                .map_err(|e| std::io::Error::other(e.to_string()))?;
            let _ = std::fs::remove_file(dir().join("playback.jsonl"));
            std::fs::write(
                dir().join("last.json"),
                serde_json::to_vec_pretty(&r).unwrap_or_default(),
            )?;
            Ok(r.playback.len())
        });
        match sent {
            Ok(n) => log::info!("telemetry: counted, with {n} playback records"),
            Err(e) => {
                log::info!("telemetry: not sent ({e}); again in {RETRY:?}");
                std::thread::sleep(RETRY);
            }
        }
    }
}

/// What was sent last, as sent, for Settings to show.
pub fn last_report() -> Option<String> {
    std::fs::read_to_string(dir().join("last.json")).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("matte-telemetry-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn rec(codec: &str) -> PlaybackRecord {
        PlaybackRecord {
            video_codec: codec.into(),
            width: 3840,
            height: 2160,
            fps: 23.976,
            dynamic_range: "hdr10".into(),
            hardware_decode: true,
            audio_codec: Some("eac3".into()),
            audio_channels: Some(6),
            outcome: "opened".into(),
            failure: None,
        }
    }

    #[test]
    fn the_id_is_random_and_kept() {
        let d = tmp("id");
        let a = box_id(&d).unwrap();
        assert_eq!(a.len(), 32);
        assert_eq!(box_id(&d).unwrap(), a);
        assert_ne!(box_id(&tmp("id2")).unwrap(), a);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn records_are_bounded_and_dropped_unless_shared() {
        let d = tmp("rec");
        for c in ["a", "b", "c"] {
            append(&d, &rec(c), 2).unwrap();
        }
        let r = report(&d, "0.2.0", "intel", true, 1_800_000_123).unwrap();
        assert_eq!(r.hour, 1_800_000_000);
        let codecs: Vec<_> = r.playback.iter().map(|p| p.video_codec.as_str()).collect();
        assert_eq!(codecs, ["b", "c"], "the oldest go first");
        // Not shared: none sent, and the ones kept are deleted.
        let r = report(&d, "0.2.0", "intel", false, 1_800_000_123).unwrap();
        assert!(r.playback.is_empty());
        assert!(!d.join("playback.jsonl").exists());
        // Nothing but formats: no title, file or URL field exists.
        let json = serde_json::to_string(&rec("hevc")).unwrap();
        for word in ["title", "uri", "url", "file", "path", "server"] {
            assert!(!json.contains(word), "{json}");
        }
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn once_every_period() {
        let h = 3600;
        assert_eq!(due_in(None, 24, 100 * h), Duration::ZERO);
        assert_eq!(
            due_in(Some(100 * h), 24, 110 * h),
            Duration::from_secs(14 * h)
        );
        assert_eq!(due_in(Some(100 * h), 24, 124 * h), Duration::ZERO);
        // A clock that went back: due now rather than in years.
        assert_eq!(due_in(Some(200 * h), 24, 100 * h), Duration::ZERO);
    }
}
