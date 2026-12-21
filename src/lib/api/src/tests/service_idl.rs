//! The service control API against its IDL.

use super::*;

#[test]
fn service_matches_its_idl() {
    use service::*;
    let i = idl::parse(idl::SERVICE);
    check_method(
        &i,
        ATTACH,
        &Attach {
            app: "a".into(),
            uid: 1,
            api: "ui".into(),
            media: Media::None,
        },
        &Empty {},
    );
    check_method(&i, DETACH, &Detach { app: "a".into() }, &Empty {});
    check_error(&i, ERROR_UNKNOWN_API);
}
