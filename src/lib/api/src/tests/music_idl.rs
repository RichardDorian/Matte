//! The music API against its IDL.

use super::*;

#[test]
fn music_matches_its_idl() {
    use music::*;
    let i = idl::parse(idl::MUSIC);
    let s = || Some("s".to_string());
    let full = Play {
        items: vec![Item {
            url: "u".into(),
            title: s(),
            artists: Some(vec![]),
            album: s(),
            album_artist: s(),
            track: Some(1),
            date: s(),
            genres: Some(vec![]),
            cover: s(),
            duration_ms: Some(1),
        }],
        start: Some(0),
        start_ms: Some(0),
        headers: Some(vec![Header {
            name: "a".into(),
            value: "b".into(),
        }]),
    };
    check_method(&i, PLAY, &full, &Empty {});
    assert_eq!(keys(&full.items[0]), set(i.type_fields("Item").unwrap()));
    assert_eq!(
        keys(&full.headers.unwrap()[0]),
        set(i.type_fields("Header").unwrap())
    );
    let ev = Event {
        kind: EventKind::Progress,
        index: Some(0),
        position_ms: Some(0),
        duration_ms: Some(0),
        paused: Some(false),
        error: s(),
    };
    check_method(&i, EVENTS, &Empty {}, &ev);
    for e in [
        ERROR_BAD_URL,
        ERROR_BAD_PICTURE,
        ERROR_TOO_MUCH,
        ERROR_ALREADY_LISTENING,
    ] {
        check_error(&i, e);
    }
}
