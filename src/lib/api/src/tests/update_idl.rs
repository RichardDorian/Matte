//! The update API against its IDL.

use super::*;

#[test]
fn update_matches_its_idl() {
    use update::*;
    let i = idl::parse(idl::UPDATE);
    let full = Status {
        slot: "a".into(),
        version: "0.2.0".into(),
        board: "intel".into(),
        channel: Channel::Beta,
        state: State::Downloading,
        progress: Some(500),
        reason: Some("r".into()),
        available: Some("0.2.1".into()),
        checked_at: Some(1),
        rolled_back: Some("0.2.1".into()),
    };
    assert_eq!(keys(&full), set(i.type_fields("Status").unwrap()));
    let reply = StatusReply { status: full };
    check_method(&i, GET_STATUS, &Empty {}, &reply);
    check_method(&i, MONITOR, &Empty {}, &reply);
    check_method(&i, SET_CHANNEL, &SetChannel { channel: Channel::Nightly }, &Empty {});
    for m in [CHECK, APPLY, REBOOT] {
        check_method(&i, m, &Empty {}, &Empty {});
    }
    for e in [ERROR_NOTHING_TO_APPLY, ERROR_NOT_READY, ERROR_BUSY] {
        check_error(&i, e);
    }
    assert_eq!(i.methods.len(), 6);
    // An older reader takes a newer status with fields it doesn't know.
    let newer = r#"{"slot":"b","version":"0.3.0","board":"rpi4","channel":"stable","state":"idle","new_field":1}"#;
    assert_eq!(serde_json::from_str::<Status>(newer).unwrap().slot, "b");
}
