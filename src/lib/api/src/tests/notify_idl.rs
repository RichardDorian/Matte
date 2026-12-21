//! The notification API against its IDL.

use super::*;

#[test]
fn notify_matches_its_idl() {
    use notify::*;
    let i = idl::parse(idl::NOTIFY);
    check_method(
        &i,
        NOTIFY,
        &Notify {
            text: "t".into(),
            tone: Tone::Info,
            history: false,
        },
        &Empty {},
    );
    for e in [ERROR_TOO_LONG, ERROR_TOO_OFTEN] {
        check_error(&i, e);
    }
    assert_eq!(i.methods.len(), 1);
}
