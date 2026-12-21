//! The storage API against its IDL.

use super::*;

#[test]
fn storage_matches_its_idl() {
    use storage::*;
    let i = idl::parse(idl::STORAGE);
    let e = Entry {
        handle: "h".into(),
        name: "n".into(),
        kind: Kind::File,
        size: Some(1),
    };
    assert_eq!(keys(&e), set(i.type_fields("Entry").unwrap()));
    check_method(
        &i,
        LOCATIONS,
        &Empty {},
        &LocationsReply { locations: vec![] },
    );
    check_method(
        &i,
        LIST,
        &List {
            handle: "h".into(),
            offset: 0,
        },
        &ListReply {
            entries: vec![],
            truncated: false,
        },
    );
    check_method(
        &i,
        OPEN,
        &Open {
            handle: "h".into(),
            write: false,
        },
        &OpenReply { size: 0 },
    );
    check_method(
        &i,
        CREATE,
        &Create {
            directory: "d".into(),
            name: "n".into(),
        },
        &CreateReply { handle: "h".into() },
    );
    for e in [
        ERROR_NOT_FOUND,
        ERROR_PERMISSION_DENIED,
        ERROR_INVALID_NAME,
        ERROR_EXISTS,
    ] {
        check_error(&i, e);
    }
    assert_eq!(i.methods.len(), 4);
}
