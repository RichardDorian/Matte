//! The lifecycle API against its IDL.

use super::*;

#[test]
fn lifecycle_matches_its_idl() {
    use lifecycle::*;
    let i = idl::parse(idl::LIFECYCLE);
    check_method(&i, READY, &Empty {}, &Empty {});
    let ev = Event {
        kind: EventKind::Open,
        uri: Some("x".into()),
    };
    check_method(&i, EVENTS, &Empty {}, &EventReply { event: ev.clone() });
    assert_eq!(keys(&ev), set(i.type_fields("Event").unwrap()));
    check_method(&i, REQUEST_QUIT, &Empty {}, &Empty {});
    check_method(&i, OPEN_URL, &OpenUrl { uri: "x".into() }, &Empty {});
    for e in [ERROR_NO_HANDLER, ERROR_ALREADY_LISTENING, ERROR_INVALID_URI] {
        check_error(&i, e);
    }
    assert_eq!(i.methods.len(), 4, "a method of the IDL has no Rust name");
}
