//! The lifecycle API against its IDL.

use super::*;

#[test]
fn lifecycle_matches_its_idl() {
    use lifecycle::*;
    let i = idl::parse(idl::LIFECYCLE);
    let intent = Intent {
        kind: IntentKind::Uri,
        uri: Some("x".into()),
    };
    assert_eq!(keys(&intent), set(i.type_fields("Intent").unwrap()));
    let ev = Event {
        kind: EventKind::Open,
        intent: Some(intent.clone()),
    };
    assert_eq!(keys(&ev), set(i.type_fields("Event").unwrap()));
    check_method(&i, READY, &Empty {}, &Empty {});
    check_method(&i, EVENTS, &Empty {}, &EventReply { event: ev });
    check_method(&i, REQUEST_QUIT, &Empty {}, &Empty {});
    check_method(&i, SEND_INTENT, &SendIntent { intent }, &Empty {});
    for e in [ERROR_ALREADY_LISTENING, ERROR_INVALID_INTENT] {
        check_error(&i, e);
    }
    assert_eq!(i.methods.len(), 4, "a method of the IDL has no Rust name");
}
