//! The wakelock API against its IDL.

use super::*;

#[test]
fn wakelock_matches_its_idl() {
    use wakelock::*;
    let i = idl::parse(idl::WAKELOCK);
    check_method(&i, ACQUIRE, &Acquire { kind: Kind::Screen }, &Empty {});
    check_method(&i, RELEASE, &Empty {}, &Empty {});
    assert_eq!(serde_json::to_value(Kind::Screen).unwrap(), "screen");
    assert_eq!(serde_json::to_value(Kind::System).unwrap(), "system");
    assert_eq!(i.methods.len(), 2, "a method of the IDL has no Rust name");
}
