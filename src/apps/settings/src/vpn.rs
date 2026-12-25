//! Network > VPN, a page of its own (decision 0032): the
//! WireGuard configurations netd has saved, and adding one, from a file on a USB drive or typed.
//! Tailscale is one of the VPNs too, added from the same place
//! (tailscale.rs, decision 0059).
//! Both ways end on the same page, which says what the VPN does before
//! anything is saved. A saved one is changed field by field; its keys stay
//! in netd, so they can be replaced but not seen.

use super::*;
use matte_app::TextLayout;
use matte_wireguard::{Config, Endpoint, Key, Typed};
use std::io::Read;
use std::path::{Path, PathBuf};
use stats::Readings;

mod actions;
mod rows;
mod stats;

/// A page open over Network, innermost last in `VpnUi::pages`.
#[derive(Debug, Clone, PartialEq)]
pub enum VpnPage {
    /// The saved ones, and adding one. The others open over it.
    List,
    /// A saved one, by id.
    Saved(String),
    /// Add a VPN: how.
    Add,
    /// The files found on USB drives.
    Usb,
    /// Its fields, typed.
    Type,
    /// What was read or typed, before it is saved.
    Review,
    /// A saved one's fields, being changed.
    Edit(String),
    /// What the one in use has carried.
    Stats(String),
    /// Tailscale's: downloading, signing in, the tailnet.
    Tailscale,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Name,
    PrivateKey,
    Address,
    PublicKey,
    Endpoint,
    AllowedIps,
    Dns,
    PresharedKey,
    Mtu,
    Keepalive,
    ListenPort,
}

impl Field {
    pub const ALL: [Field; 11] = [
        Field::Name,
        Field::PrivateKey,
        Field::Address,
        Field::PublicKey,
        Field::Endpoint,
        Field::AllowedIps,
        Field::Dns,
        Field::PresharedKey,
        Field::Mtu,
        Field::Keepalive,
        Field::ListenPort,
    ];

    fn label(self) -> String {
        match self {
            Field::Name => tr!("Name"),
            Field::PrivateKey => tr!("Private key"),
            Field::Address => tr!("Address"),
            Field::PublicKey => tr!("Server's public key"),
            Field::Endpoint => tr!("Server"),
            Field::AllowedIps => tr!("Networks"),
            Field::Dns => "DNS".into(),
            Field::PresharedKey => tr!("Preshared key"),
            Field::Mtu => "MTU".into(),
            Field::Keepalive => tr!("Persistent keepalive"),
            Field::ListenPort => tr!("Listen port"),
        }
    }

    fn description(self) -> String {
        match self {
            Field::Name => tr!("What to call this VPN."),
            Field::PrivateKey => tr!("PrivateKey in the box's configuration: 44 characters, ending with =."),
            Field::Address => tr!("The box's address in the VPN, like 10.8.0.2/32."),
            Field::PublicKey => tr!("PublicKey of the server: 44 characters, ending with =."),
            Field::Endpoint => tr!("Endpoint: the server's address and port, like vpn.example.org:51820."),
            Field::AllowedIps => tr!("AllowedIPs: what goes through the VPN, like 192.168.1.0/24. 0.0.0.0/0 is everything."),
            Field::Dns => tr!("Empty: the network's own."),
            Field::PresharedKey => tr!("Only if the server asks for one."),
            Field::Mtu => tr!("Auto is 1420. Try 1280 if things hang."),
            Field::Keepalive => tr!("Auto is 25 seconds."),
            Field::ListenPort => tr!("Auto is any free port."),
        }
    }

    fn secret(self) -> bool {
        matches!(self, Field::PrivateKey | Field::PresharedKey)
    }

    fn required(self) -> bool {
        !self.advanced() && !matches!(self, Field::Name | Field::Dns | Field::PresharedKey)
    }

    /// Numbers few need to change: last, under their own header.
    fn advanced(self) -> bool {
        matches!(self, Field::Mtu | Field::Keepalive | Field::ListenPort)
    }

    /// Why `text` can't be this field's value.
    fn check(self, text: &str) -> Result<(), String> {
        if text.is_empty() {
            return Ok(());
        }
        let networks = |t: &str| match matte_wireguard::parse_cidrs(t)? {
            (v4, _) if v4.is_empty() => Err(tr!("Needs an IPv4 address")),
            _ => Ok(()),
        };
        let number = |range: std::ops::RangeInclusive<u16>| match text.parse::<u16>() {
            Ok(n) if range.contains(&n) => Ok(()),
            _ => Err(tr!("A number from {} to {}", range.start(), range.end())),
        };
        match self {
            Field::Name => Ok(()),
            Field::Mtu => number(matte_wireguard::MTU_RANGE),
            Field::Keepalive | Field::ListenPort => number(1..=u16::MAX),
            Field::PrivateKey | Field::PublicKey | Field::PresharedKey => {
                Key::parse(text).map(drop)
            }
            Field::Address | Field::AllowedIps => networks(text),
            Field::Endpoint => Endpoint::parse(text).map(drop),
            Field::Dns => match matte_wireguard::parse_dns(text) {
                (_, 0) => Ok(()),
                _ => Err(tr!("DNS servers are IPv4 addresses, like 10.8.0.1")),
            },
        }
    }
}

/// VPNs the box doesn't have yet, shown where they will be added.
const NOT_YET: [(&str, &str); 1] = [("OpenVPN", "From a provider's or a company's .ovpn file.")];

/// A `.conf` file on a drive.
#[derive(Debug, Clone, PartialEq)]
pub struct UsbFile {
    pub path: PathBuf,
    /// The file's name, without `.conf`.
    pub name: String,
    pub drive: String,
}

/// What is about to be saved.
struct Draft {
    name: String,
    text: String,
    config: Config,
}

#[derive(Default)]
pub struct VpnUi {
    pub pages: Vec<VpnPage>,
    /// The drives, as devd last listed them.
    volumes: Vec<Volume>,
    /// `None` while they are being read.
    files: Option<Vec<UsbFile>>,
    typed: Typed,
    typed_name: String,
    draft: Option<Draft>,
    /// While a saved one is changed: what it was when its fields opened.
    before: Option<VpnProfile>,
    /// And its preshared key is to be removed.
    drop_preshared: bool,
    readings: Readings,
    /// Tailscale is being downloaded to be used.
    pub tailscale_connect: bool,
    /// Its sign-in code, and the address it is of.
    pub code: Option<(String, slint::Image)>,
}

impl VpnUi {
    fn field(&self, f: Field) -> &str {
        let t = &self.typed;
        match f {
            Field::Name => &self.typed_name,
            Field::PrivateKey => &t.private_key,
            Field::Address => &t.address,
            Field::PublicKey => &t.public_key,
            Field::Endpoint => &t.endpoint,
            Field::AllowedIps => &t.allowed_ips,
            Field::Dns => &t.dns,
            Field::PresharedKey => &t.preshared_key,
            Field::Mtu => &t.mtu,
            Field::Keepalive => &t.keepalive,
            Field::ListenPort => &t.listen_port,
        }
    }

    fn field_mut(&mut self, f: Field) -> &mut String {
        let t = &mut self.typed;
        match f {
            Field::Name => &mut self.typed_name,
            Field::PrivateKey => &mut t.private_key,
            Field::Address => &mut t.address,
            Field::PublicKey => &mut t.public_key,
            Field::Endpoint => &mut t.endpoint,
            Field::AllowedIps => &mut t.allowed_ips,
            Field::Dns => &mut t.dns,
            Field::PresharedKey => &mut t.preshared_key,
            Field::Mtu => &mut t.mtu,
            Field::Keepalive => &mut t.keepalive,
            Field::ListenPort => &mut t.listen_port,
        }
    }

    /// Every page closed: nothing typed or read is kept.
    pub fn reset(&mut self) {
        self.pages.clear();
        self.forget();
    }

    /// Nothing typed or read is kept.
    fn forget(&mut self) {
        self.draft = None;
        self.clear_fields();
    }

    fn clear_fields(&mut self) {
        self.typed = Typed::default();
        self.typed_name.clear();
        self.before = None;
        self.drop_preshared = false;
    }

    /// Fill the fields with a saved one's; its keys are left empty.
    fn edit(&mut self, p: VpnProfile) {
        self.clear_fields();
        self.typed_name = p.name.clone();
        self.typed = Typed {
            address: p.address.clone(),
            public_key: p.public_key.clone(),
            endpoint: p.endpoint.clone(),
            allowed_ips: p.server_routes.join(", "),
            dns: p.dns.join(", "),
            mtu: number(p.mtu),
            listen_port: number(p.listen_port),
            keepalive: number(p.keepalive),
            ..Default::default()
        };
        self.before = Some(p);
    }

    /// A key left empty while a saved one is changed stays as it is.
    fn keeps(&self, f: Field) -> bool {
        self.field(f).is_empty()
            && self.before.as_ref().is_some_and(|b| match f {
                Field::PrivateKey => true,
                Field::PresharedKey => b.preshared_key && !self.drop_preshared,
                _ => false,
            })
    }

    /// The first field that can't be saved as it is.
    fn wrong_field(&self) -> Option<Field> {
        Field::ALL.into_iter().find(|f| {
            let t = self.field(*f);
            (f.required() && t.is_empty() && !self.keeps(*f)) || f.check(t).is_err()
        })
    }

    /// What differs from the saved one.
    fn changes(&self) -> VpnChanges {
        let Some(b) = &self.before else {
            return VpnChanges::default();
        };
        let t = &self.typed;
        let changed = |new: &str, old: &str| (new != old).then(|| new.to_string());
        VpnChanges {
            name: changed(&self.typed_name, &b.name),
            private_key: changed(&t.private_key, ""),
            address: changed(&t.address, &b.address),
            public_key: changed(&t.public_key, &b.public_key),
            endpoint: changed(&t.endpoint, &b.endpoint),
            allowed_ips: changed(&t.allowed_ips, &b.server_routes.join(", ")),
            dns: changed(&t.dns, &b.dns.join(", ")),
            preshared_key: match t.preshared_key.as_str() {
                "" => self.drop_preshared.then(String::new),
                k => Some(k.into()),
            },
            mtu: changed(&t.mtu, &number(b.mtu)),
            listen_port: changed(&t.listen_port, &number(b.listen_port)),
            keepalive: changed(&t.keepalive, &number(b.keepalive)),
        }
    }
}

/// A number as its field shows it; empty: Auto.
fn number(n: Option<u16>) -> String {
    n.map(|n| n.to_string()).unwrap_or_default()
}

/// The `.conf` files at the top of a drive and in its `wireguard` folder.
fn find_files(volumes: &[Volume]) -> Vec<UsbFile> {
    let mut out = Vec::new();
    for v in volumes {
        let VolumeState::Mounted { path, .. } = &v.state else {
            continue;
        };
        let drive = v.label.clone().unwrap_or_else(|| tr!("USB drive"));
        for dir in [PathBuf::from(path), Path::new(path).join("wireguard")] {
            for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let p = e.path();
                let conf = p
                    .extension()
                    .is_some_and(|x| x.eq_ignore_ascii_case("conf"));
                let name = p.file_stem().map(|s| s.to_string_lossy().into_owned());
                // Regular files only (file_type doesn't follow links);
                // macOS leaves "._name.conf" next to a file it copies.
                if let (true, Some(name), Ok(t)) = (conf, name, e.file_type()) {
                    if t.is_file() && !name.starts_with('.') {
                        out.push(UsbFile {
                            path: p,
                            name,
                            drive: drive.clone(),
                        });
                    }
                }
            }
        }
    }
    out.sort_by(|a, b| (&a.drive, &a.name).cmp(&(&b.drive, &b.name)));
    out.truncate(100);
    out
}

fn read_file(path: &Path) -> Result<String, String> {
    let mut b = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| {
            f.take(matte_wireguard::MAX_BYTES as u64 + 1)
                .read_to_end(&mut b)
        })
        .map_err(|e| {
            log::warn!("vpn: {}: {e}", path.display());
            tr!("The file couldn't be read")
        })?;
    String::from_utf8(b).map_err(|_| tr!("This isn't a WireGuard configuration"))
}

/// "Everything", or the networks.
fn routes_label(routes: &[String]) -> String {
    let has = |n: &str| routes.iter().any(|r| r == n);
    if has("0.0.0.0/0") || (has("0.0.0.0/1") && has("128.0.0.0/1")) {
        return tr!("Everything");
    }
    match routes {
        [a, b, c, rest @ ..] if !rest.is_empty() => {
            tr!("{}, {}, {} and {} more", a, b, c, rest.len())
        }
        r => r.join(", "),
    }
}

impl Settings {
    pub(super) fn volumes(&self) -> &[Volume] {
        &self.vpn.volumes
    }

    /// The VPN page on screen, if one is.
    pub(super) fn vpn_page(&self) -> Option<&VpnPage> {
        self.vpn
            .pages
            .last()
            .filter(|_| {
                self.nav.sub_depth() > 0
                    && self.nav.settings_cat == CAT_NETWORK
                    && self.page().is_none()
            })
    }

    fn vpn_status(&self) -> Option<&VpnStatus> {
        self.net.as_ref()?.vpn.as_ref()
    }

    pub(super) fn vpn_profile(&self, id: &str) -> Option<&VpnProfile> {
        self.vpn_status()?.profiles.iter().find(|p| p.id == id)
    }

    /// A VPN's name: a saved one's, or Tailscale.
    pub(super) fn vpn_name(&self, id: &str) -> Option<String> {
        match id {
            TAILSCALE => self.tailscale_added().then(|| "Tailscale".into()),
            _ => self.vpn_profile(id).map(|p| p.name.clone()),
        }
    }

    /// Tailscale's page, over the list.
    pub(super) fn vpn_open_tailscale(&mut self) {
        self.back_to_vpn_list();
        self.open_vpn_page(VpnPage::Tailscale);
    }

    fn open_vpn_page(&mut self, p: VpnPage) {
        // Not one of `pages`: those pages are VPN's own.
        self.pages.truncate(self.nav.sub_depth());
        self.vpn.pages.push(p);
        self.nav.open_sub_page();
    }

    /// Back on a VPN page.
    pub(super) fn vpn_page_closed(&mut self) {
        match self.vpn.pages.pop() {
            Some(VpnPage::Review) => self.vpn.draft = None,
            // Back to how to add one: what was typed is kept until then.
            Some(VpnPage::Add) => self.vpn.forget(),
            Some(VpnPage::Edit(_)) => self.vpn.clear_fields(),
            _ => {}
        }
    }

    /// Back to the list, from however deep.
    fn back_to_vpn_list(&mut self) {
        while self.vpn.pages.len() > 1 {
            self.vpn.pages.pop();
            self.nav.close_sub_page();
        }
        self.vpn.forget();
    }

    pub(super) fn vpn_title(&self, p: &VpnPage) -> String {
        match p {
            VpnPage::Saved(id) => self
                .vpn_profile(id)
                .map_or_else(|| "VPN".into(), |p| p.name.clone()),
            VpnPage::Stats(_) => tr!("Statistics"),
            VpnPage::Edit(id) => self
                .vpn_profile(id)
                .map_or_else(|| tr!("Edit"), |p| tr!("Edit {}", p.name)),
            VpnPage::List => "VPN".into(),
            VpnPage::Tailscale => "Tailscale".into(),
            VpnPage::Add => tr!("Add a VPN"),
            VpnPage::Usb => tr!("From a USB drive"),
            VpnPage::Type => tr!("Type it in"),
            VpnPage::Review => self
                .vpn
                .draft
                .as_ref()
                .map_or_else(|| "VPN".into(), |d| d.name.clone()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_are_checked_as_typed() {
        let key = "xTIBA5rboUvnH4htodjb6e697QjLERt1NAB4mZqp8Dg=";
        assert!(Field::PrivateKey.check(key).is_ok());
        assert!(Field::PrivateKey.check(&key[..43]).is_err());
        assert!(Field::Address.check("10.8.0.2/32").is_ok());
        assert!(Field::Address.check("fd00::2/128").is_err());
        assert!(Field::AllowedIps
            .check("10.8.0.0/24, 192.168.1.0/24")
            .is_ok());
        assert!(Field::Endpoint.check("vpn.example.org").is_err());
        assert!(Field::Dns.check("lan").is_err());
        assert!(Field::Mtu.check("1280").is_ok());
        assert!(Field::Mtu.check("100").is_err());
        assert!(Field::Keepalive.check("0").is_err());
        assert!(Field::ListenPort.check("70000").is_err());
        assert!(Field::ALL.iter().all(|f| f.check("").is_ok()));
    }

    #[test]
    fn an_edit_sends_only_what_changed() {
        let key = "xTIBA5rboUvnH4htodjb6e697QjLERt1NAB4mZqp8Dg=";
        let mut ui = VpnUi::default();
        assert_eq!(ui.wrong_field(), Some(Field::PrivateKey), "a new one");
        ui.edit(VpnProfile {
            name: "Home".into(),
            address: "10.8.0.2/32".into(),
            endpoint: "vpn.example.org:51820".into(),
            public_key: key.into(),
            preshared_key: true,
            routes: vec!["10.8.0.0/24".into(), "10.9.0.0/24".into()],
            server_routes: vec!["10.8.0.0/24".into()],
            ..Default::default()
        });
        assert_eq!(ui.wrong_field(), None, "its keys needn't be typed again");
        assert_eq!(ui.changes(), VpnChanges::default());
        *ui.field_mut(Field::Dns) = "10.8.0.1".into();
        ui.drop_preshared = true;
        *ui.field_mut(Field::Mtu) = "1280".into();
        let want = VpnChanges {
            dns: Some("10.8.0.1".into()),
            preshared_key: Some(String::new()),
            mtu: Some("1280".into()),
            ..Default::default()
        };
        assert_eq!(ui.changes(), want);
        ui.field_mut(Field::Endpoint).clear();
        assert_eq!(ui.wrong_field(), Some(Field::Endpoint));
        ui.clear_fields();
        assert_eq!(ui.changes(), VpnChanges::default());
    }

    #[test]
    fn long_route_lists_are_cut() {
        let r = |v: &[&str]| routes_label(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(r(&["a", "b", "c"]), "a, b, c");
        assert_eq!(r(&["a", "b", "c", "d", "e"]), "a, b, c and 2 more");
        assert_eq!(r(&["10.0.0.0/8", "0.0.0.0/0"]), "Everything");
    }

    #[test]
    fn finds_configurations_on_drives() {
        let d = std::env::temp_dir().join(format!("matte-vpn-usb-{}", std::process::id()));
        std::fs::create_dir_all(d.join("wireguard")).unwrap();
        for f in [
            "home.conf",
            "._home.conf",
            "film.mkv",
            "wireguard/Work.CONF",
        ] {
            std::fs::write(d.join(f), "x").unwrap();
        }
        std::os::unix::fs::symlink("/etc/passwd", d.join("link.conf")).unwrap();
        let v = |state| Volume {
            id: "sda1".into(),
            label: Some("KEYS".into()),
            fstype: "vfat".into(),
            format: "FAT32".into(),
            size_bytes: 0,
            state,
            optical: false,
            disc: false,
        };
        let mounted = v(VolumeState::Mounted {
            path: d.to_string_lossy().into_owned(),
            read_only: true,
            free_bytes: 0,
        });
        let names: Vec<String> = find_files(&[mounted, v(VolumeState::Unsupported)])
            .into_iter()
            .map(|f| f.name)
            .collect();
        assert_eq!(names, ["Work", "home"]);
        std::fs::write(
            d.join("big.conf"),
            vec![b'#'; matte_wireguard::MAX_BYTES * 2],
        )
        .unwrap();
        let big = read_file(&d.join("big.conf")).unwrap();
        assert!(matte_wireguard::parse(&big).is_err());
        std::fs::remove_dir_all(&d).unwrap();
    }
}
