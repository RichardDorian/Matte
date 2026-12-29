use crate::rpc::*;
use crate::wire::*;
use crate::*;
use std::collections::BTreeSet;
use std::io::{Read, Seek, Write};
use std::os::fd::{AsFd, FromRawFd, OwnedFd};
use std::os::unix::net::UnixStream;

mod music_idl;
mod player_idl;
mod content_idl;
mod notify_idl;
mod audio_idl;
mod wakelock_idl;
mod lifecycle_idl;
mod ui_idl;
mod storage_idl;
mod update_idl;
mod service_idl;
mod apps_idl;
mod appd_idl;
mod wire;
mod rpc;

fn keys<T: serde::Serialize>(v: &T) -> BTreeSet<String> {
    serde_json::to_value(v)
        .unwrap()
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect()
}

fn set(v: &[String]) -> BTreeSet<String> {
    v.iter().cloned().collect()
}

/// Every method the Rust side names is declared, with the same fields.
fn check_method<I: serde::Serialize, O: serde::Serialize>(
    idl: &idl::Interface,
    method: &str,
    input: &I,
    output: &O,
) {
    let short = method.strip_prefix(&format!("{}.", idl.name)).unwrap();
    let (_, i, o) = idl
        .method(short)
        .unwrap_or_else(|| panic!("{method} isn't in the IDL"));
    assert_eq!(keys(input), set(i), "{method} input");
    assert_eq!(keys(output), set(o), "{method} output");
}

fn check_error(idl: &idl::Interface, error: &str) {
    let short = error.strip_prefix(&format!("{}.", idl.name)).unwrap();
    assert!(idl.error(short).is_some(), "{error} isn't in the IDL");
}

#[test]
fn every_idl_names_its_interface_and_parses() {
    for (text, name) in [
        (idl::LIFECYCLE, lifecycle::INTERFACE),
        (idl::UI, ui::INTERFACE),
        (idl::STORAGE, storage::INTERFACE),
        (idl::APPD, appd::INTERFACE),
        (idl::APPS, apps::INTERFACE),
        (idl::SERVICE, service::INTERFACE),
        (idl::PLAYER, player::INTERFACE),
        (idl::MUSIC, music::INTERFACE),
        (idl::CONTENT, content::INTERFACE),
        (idl::NOTIFY, notify::INTERFACE),
        (idl::UPDATE, update::INTERFACE),
        (idl::AUDIO, audio::INTERFACE),
        (idl::WAKELOCK, wakelock::INTERFACE),
    ] {
        let i = idl::parse(text);
        assert_eq!(i.name, name);
        assert!(!i.methods.is_empty());
    }
}

fn pair() -> (Connection, Connection) {
    let (a, b) = UnixStream::pair().unwrap();
    (Connection::new(a), Connection::new(b))
}
