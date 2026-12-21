//! The saved configurations: one file each in /data/wireguard, private to
//! root, its first line the name the viewer gave it.

use super::{FILES, MAX_NAME, MAX_PROFILES};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use matte_ipc::*;
use matte_wireguard::{Config, Setting};

pub(super) struct Saved {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) config: Config,
}

pub(super) fn dir() -> PathBuf {
    matte_settings::data_dir().join("wireguard")
}

/// An id is ours: 8 hex digits, so never a path.
fn valid_id(id: &str) -> bool {
    id.len() == 8 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The name on one line, at most `MAX_NAME` characters.
fn clean_name(name: &str) -> String {
    let n: String = name
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(MAX_NAME)
        .collect();
    match n.trim() {
        "" => "WireGuard".into(),
        n => n.into(),
    }
}

// The line naming the tunnel in its .conf file.
const NAME_LINE: &str = "# Matte name: ";

pub(super) fn load(dir: &Path) -> Vec<Saved> {
    let mut v: Vec<Saved> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let file = e.file_name().into_string().ok()?;
            let id = file.strip_suffix(".conf").filter(|i| valid_id(i))?;
            let text = std::fs::read_to_string(e.path())
                .map_err(|e| log::error!("vpn: {file}: {e}"))
                .ok()?;
            let name = text.lines().next()?.strip_prefix(NAME_LINE)?;
            let config = matte_wireguard::parse(&text)
                .map_err(|e| log::error!("vpn: {file}: {e}"))
                .ok()?;
            Some(Saved {
                id: id.into(),
                name: name.into(),
                config,
            })
        })
        .collect();
    v.sort_by(|a, b| (a.name.to_lowercase(), &a.id).cmp(&(b.name.to_lowercase(), &b.id)));
    v
}

pub(super) fn save(dir: &Path, name: &str, text: &str) -> Result<String, String> {
    matte_wireguard::parse(text)?;
    let _one = FILES.lock().unwrap();
    if load(dir).len() >= MAX_PROFILES {
        return Err(matte_i18n::tr!("Too many VPNs are saved. Remove one first.").into());
    }
    let mut r = [0u8; 4];
    if unsafe { libc::getrandom(r.as_mut_ptr().cast(), r.len(), 0) } != r.len() as isize {
        return Err(matte_i18n::tr!("The VPN couldn't be saved. Try again.").into());
    }
    let id = format!("{:08x}", u32::from_ne_bytes(r));
    write(dir, &id, name, text)?;
    Ok(id)
}

/// Write a configuration's file, whole or not at all.
fn write(dir: &Path, id: &str, name: &str, text: &str) -> Result<(), String> {
    let text = text.trim_start_matches('\u{feff}');
    let tmp = dir.join("new.tmp");
    let write = || -> std::io::Result<()> {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)?;
        let _ = std::fs::remove_file(&tmp);
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp)?;
        write!(f, "{NAME_LINE}{}\n{text}", clean_name(name))?;
        f.sync_all()?;
        std::fs::rename(&tmp, dir.join(format!("{id}.conf")))
    };
    write().map_err(|e| {
        log::error!("vpn: can't save: {e}");
        let _ = std::fs::remove_file(&tmp);
        matte_i18n::tr!("The VPN couldn't be saved. Try again.")
    })
}

/// Change a saved one: only what `c` names, the rest of its file is kept.
pub(super) fn change(dir: &Path, id: &str, c: VpnChanges) -> Result<(), String> {
    let gone = || matte_i18n::tr!("This VPN isn't saved");
    if !valid_id(id) {
        return Err(gone());
    }
    let _one = FILES.lock().unwrap();
    let file = std::fs::read_to_string(dir.join(format!("{id}.conf"))).map_err(|_| gone())?;
    let (first, text) = file.split_once('\n').ok_or_else(gone)?;
    let name = c
        .name
        .unwrap_or_else(|| first.strip_prefix(NAME_LINE).unwrap_or("").into());
    let changes: Vec<(Setting, String)> = [
        (Setting::PrivateKey, c.private_key),
        (Setting::Address, c.address),
        (Setting::Dns, c.dns),
        (Setting::PublicKey, c.public_key),
        (Setting::PresharedKey, c.preshared_key),
        (Setting::Endpoint, c.endpoint),
        (Setting::AllowedIps, c.allowed_ips),
        (Setting::Mtu, c.mtu),
        (Setting::ListenPort, c.listen_port),
        (Setting::Keepalive, c.keepalive),
    ]
    .into_iter()
    .filter_map(|(s, v)| Some((s, v?)))
    .collect();
    write(dir, id, &name, &matte_wireguard::edit(text, &changes)?)
}

pub(super) fn remove(dir: &Path, id: &str) -> Result<(), String> {
    if !valid_id(id) {
        return Err(matte_i18n::tr!("This VPN isn't saved").into());
    }
    let _one = FILES.lock().unwrap();
    match std::fs::remove_file(dir.join(format!("{id}.conf"))) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            log::error!("vpn: can't remove {id}: {e}");
            Err(matte_i18n::tr!("The VPN couldn't be removed. Try again.").into())
        }
        _ => Ok(()),
    }
}

pub(super) fn profile(s: &Saved) -> VpnProfile {
    let c = &s.config;
    let server = c.server();
    VpnProfile {
        id: s.id.clone(),
        name: s.name.clone(),
        address: c.address.to_string(),
        endpoint: server.map(|(_, e)| e.to_string()).unwrap_or_default(),
        public_key: server
            .map(|(p, _)| p.public_key.to_base64())
            .unwrap_or_default(),
        preshared_key: server.is_some_and(|(p, _)| p.preshared_key.is_some()),
        routes: c.routes().map(|r| r.to_string()).collect(),
        server_routes: server
            .map(|(p, _)| p.allowed_ips.iter().map(|r| r.to_string()).collect())
            .unwrap_or_default(),
        dns: c.dns.iter().map(|d| d.to_string()).collect(),
        mtu: c.mtu,
        // 0 is any port; and a keepalive of 0 isn't used (see KEEPALIVE).
        listen_port: c.listen_port.filter(|p| *p != 0),
        keepalive: server.and_then(|(p, _)| p.keepalive).filter(|k| *k != 0),
        notes: c.notes.clone(),
    }
}
