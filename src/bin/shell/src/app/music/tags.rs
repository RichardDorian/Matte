//! What the tags say, in words: a piece's name, its byline, its About
//! panel and its badges.

use super::*;

/// `app`'s fields, those it leaves out from `file`.
pub(in crate::app) fn merged(app: &MusicTags, file: &MusicTags) -> MusicTags {
    let s = |a: &String, f: &String| if a.is_empty() { f } else { a }.clone();
    let l = |a: &Vec<String>, f: &Vec<String>| if a.is_empty() { f } else { a }.clone();
    let mut other = app.other.clone();
    other.extend(
        file.other
            .iter()
            .filter(|o| !app.other.contains(o))
            .cloned(),
    );
    MusicTags {
        title: s(&app.title, &file.title),
        artists: l(&app.artists, &file.artists),
        album: s(&app.album, &file.album),
        album_artist: s(&app.album_artist, &file.album_artist),
        track: app.track.or(file.track),
        track_total: app.track_total.or(file.track_total),
        disc: app.disc.or(file.disc),
        disc_total: app.disc_total.or(file.disc_total),
        date: s(&app.date, &file.date),
        genres: l(&app.genres, &file.genres),
        composer: s(&app.composer, &file.composer),
        label: s(&app.label, &file.label),
        isrc: s(&app.isrc, &file.isrc),
        comment: s(&app.comment, &file.comment),
        lyrics: s(&app.lyrics, &file.lyrics),
        track_gain: s(&app.track_gain, &file.track_gain),
        album_gain: s(&app.album_gain, &file.album_gain),
        other,
    }
}

/// A piece's name: its title, else its file's.
pub(in crate::app) fn name(tags: &MusicTags, url: &str) -> String {
    if !tags.title.is_empty() {
        return tags.title.clone();
    }
    matte_app::uri::file_path(url)
        .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
        .unwrap_or_else(|| match tags.track {
            Some(n) => tr!("Track {}", n),
            None => tr!("Untitled"),
        })
}

/// "Pink Floyd · The Dark Side of the Moon · 1973".
pub(in crate::app) fn byline(t: &MusicTags) -> String {
    let artists = if t.artists.is_empty() {
        t.album_artist.clone()
    } else {
        t.artists.join(", ")
    };
    [artists.as_str(), &t.album, t.year().unwrap_or_default()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

/// Everything the tags say, for the About panel: the usual ones first, the
/// others under the file's own names. The lyrics have their own panel.
pub(in crate::app) fn about(t: &MusicTags, title: &str) -> PlayAbout {
    let of = |n: Option<u32>, total: Option<u32>| match (n, total) {
        (Some(n), Some(t)) => format!("{n} of {t}"),
        (Some(n), None) => n.to_string(),
        _ => String::new(),
    };
    let mut rows: Vec<(String, String)> = [
        (
            if t.artists.len() > 1 {
                tr!("Artists")
            } else {
                tr!("Artist")
            },
            t.artists.join(", "),
        ),
        (tr!("Album"), t.album.clone()),
        (tr!("Album artist"), t.album_artist.clone()),
        (tr!("Track"), of(t.track, t.track_total)),
        (tr!("Disc"), of(t.disc, t.disc_total)),
        (tr!("Date"), t.date.clone()),
        (tr!("Genre"), t.genres.join(", ")),
        (tr!("Composer"), t.composer.clone()),
        (tr!("Label"), t.label.clone()),
        (tr!("ISRC"), t.isrc.clone()),
        (tr!("Track gain"), t.track_gain.clone()),
        (tr!("Album gain"), t.album_gain.clone()),
        (tr!("Comment"), t.comment.clone()),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect();
    rows.extend(t.other.iter().cloned());
    rows.retain(|r| !r.1.is_empty());
    PlayAbout {
        title: title.into(),
        credits: rows,
        ..Default::default()
    }
}

/// How the file has the sound: "FLAC", "LOSSLESS", "24-BIT / 96 KHZ".
pub(in crate::app) fn badges(info: &MediaInfo, codec: &str, channels: Option<u32>) -> Vec<String> {
    let mut out = vec![codec_name(codec).to_uppercase()];
    let khz = info.sample_rate as f64 / 1000.0;
    if info.sample_bits > 0 {
        out.push(tr!("LOSSLESS"));
        if khz > 0.0 {
            out.push(format!("{}-BIT / {khz} KHZ", info.sample_bits));
        }
    }
    match channels {
        Some(1) => out.push(tr!("MONO")),
        Some(6) => out.push("5.1".into()),
        Some(8) => out.push("7.1".into()),
        _ => {}
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_apps_words_win_and_the_files_fill_in() {
        let app = MusicTags {
            title: "Time".into(),
            ..Default::default()
        };
        let file = MusicTags {
            title: "04 time".into(),
            artists: vec!["Pink Floyd".into()],
            album: "The Dark Side of the Moon".into(),
            date: "1973-03-01".into(),
            track: Some(4),
            track_total: Some(10),
            other: vec![("TBPM".into(), "120".into())],
            lyrics: "Ticking away".into(),
            ..Default::default()
        };
        let t = merged(&app, &file);
        assert_eq!(name(&t, "file:///x/a.flac"), "Time");
        assert_eq!(byline(&t), "Pink Floyd · The Dark Side of the Moon · 1973");
        let rows = about(&t, "Time").credits;
        let row = |k: &str| rows.iter().find(|r| r.0 == k).map(|r| r.1.as_str());
        assert_eq!(row("Track"), Some("4 of 10"));
        assert_eq!(row("TBPM"), Some("120"));
        assert_eq!(row("Composer"), None);
        assert_eq!(row("Lyrics"), None, "they have a panel of their own");
        let none = MusicTags::default();
        assert_eq!(name(&none, "file:///x/My%20song.mp3"), "My song");
        assert_eq!(name(&none, "https://h/a"), "Untitled");
        assert_eq!(byline(&none), "");
    }
}
