//! The audio API against its IDL, and the WAV header it writes.

use super::*;

#[test]
fn audio_matches_its_idl() {
    use audio::*;
    let i = idl::parse(idl::AUDIO);
    check_method(
        &i,
        START,
        &Start {
            rate: 44_100,
            channels: 2,
        },
        &Empty {},
    );
    for m in [PAUSE, RESUME, STOP] {
        check_method(&i, m, &Empty {}, &Empty {});
    }
    let ev = Event {
        kind: EventKind::Ended,
        error: Some("e".into()),
    };
    check_method(&i, EVENTS, &Empty {}, &EventReply { event: ev.clone() });
    assert_eq!(keys(&ev), set(i.type_fields("Event").unwrap()));
    assert_eq!(serde_json::to_value(EventKind::Started).unwrap(), "started");
    for e in [ERROR_BAD_FORMAT, ERROR_ALREADY_LISTENING] {
        check_error(&i, e);
    }
    assert!(i.error("BadFormat").unwrap().1 == ["rate", "channels"]);
    assert_eq!(i.methods.len(), 5, "a method of the IDL has no Rust name");
    assert!(Start {
        rate: 44_100,
        channels: 2
    }
    .valid());
    assert!(!Start {
        rate: 7_999,
        channels: 2
    }
    .valid());
    assert!(!Start {
        rate: 48_000,
        channels: 9
    }
    .valid());
}

#[test]
fn the_wav_header_says_what_the_samples_are() {
    let h = audio::wav_header(48_000, 2);
    assert_eq!(&h[0..4], b"RIFF");
    assert_eq!(&h[8..16], b"WAVEfmt ");
    assert_eq!(u16::from_le_bytes([h[22], h[23]]), 2);
    assert_eq!(u32::from_le_bytes([h[24], h[25], h[26], h[27]]), 48_000);
    assert_eq!(u32::from_le_bytes([h[28], h[29], h[30], h[31]]), 192_000);
    assert_eq!(&h[36..40], b"data");
}
