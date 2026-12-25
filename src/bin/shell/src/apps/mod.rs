//! Apps (decision 0022): which there are (`Registry`), the ones running
//! (`process`), and what they publish for Home (`content`).

pub mod cache;
pub mod content;
pub mod process;
pub mod sandbox;
pub mod sandbox_apis;
pub mod sandbox_audio;
pub mod stream_pipes;

use std::path::{Path, PathBuf};
use matte_app::manifest::{self, Manifest};
use matte_app::uri::{Pattern, Uri};
use matte_ipc::app::Intent;
use matte_ipc::app::AppSource;
use matte_policy::AppsPolicy;

/// Where appd keeps the apps it installed (decision 0038).
pub const SANDBOXED_APPS: &str = "/data/appd/apps";

/// An app the system can start.
#[derive(Debug, Clone)]
pub struct Entry {
    pub manifest: Manifest,
    pub source: AppSource,
}

impl Entry {
    /// May use the system API.
    pub fn system(&self) -> bool {
        self.source == AppSource::System
    }

    /// Installed by appd from an OCI artifact and run in its sandbox
    /// (decision 0037).
    pub fn sandboxed(&self) -> bool {
        self.source == AppSource::Sandboxed
    }
}

/// A folder that should have been an app and isn't.
#[derive(Debug, Clone)]
pub struct Broken {
    pub dir: PathBuf,
    pub source: AppSource,
    pub error: String,
}

/// Every app, in the order Home shows them.
#[derive(Debug, Default)]
pub struct Registry {
    pub apps: Vec<Entry>,
    pub broken: Vec<Broken>,
    /// apps.toml's choices for URIs: (pattern, app id).
    defaults: Vec<(Pattern, String)>,
}

impl Registry {
    /// Show the apps' names in `language`, those that give one.
    pub fn localize(&mut self, language: &str) {
        for e in &mut self.apps {
            e.manifest.localize(language);
        }
    }

    /// The system's apps, in the policy's folder, and those appd
    /// installed.
    pub fn load(policy: &AppsPolicy) -> Self {
        Self::scan(&policy.app_dir(), Path::new(SANDBOXED_APPS), policy)
    }

    /// The system's apps in `system` and appd's in `sandboxed`, ordered
    /// and with the apps `policy` chooses for intents.
    pub fn scan(system: &Path, sandboxed: &Path, policy: &AppsPolicy) -> Self {
        let mut r = Registry::default();
        r.add_system(system);
        r.add_sandboxed(sandboxed);
        let rank = |a: &Entry| {
            policy
                .order
                .iter()
                .position(|id| *id == a.manifest.id)
                .unwrap_or(usize::MAX)
        };
        r.apps.sort_by(|a, b| {
            rank(a).cmp(&rank(b)).then_with(|| {
                a.manifest
                    .name
                    .to_lowercase()
                    .cmp(&b.manifest.name.to_lowercase())
            })
        });
        for (pattern, id) in &policy.intents.uri {
            match Pattern::parse(pattern) {
                Ok(p) => r.defaults.push((p, id.clone())),
                Err(e) => log::warn!("apps.toml: {e}"),
            }
        }
        log::info!(
            "apps: {} ({}){}",
            r.apps.len(),
            r.apps
                .iter()
                .map(|a| a.manifest.id.as_str())
                .collect::<Vec<_>>()
                .join(", "),
            if r.broken.is_empty() {
                String::new()
            } else {
                format!(", {} refused", r.broken.len())
            }
        );
        r
    }

    /// The apps that come with the system: a folder each, with its
    /// `app.toml`.
    fn add_system(&mut self, dir: &Path) {
        let mut folders: Vec<PathBuf> = match std::fs::read_dir(dir) {
            Ok(rd) => rd
                .filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| p.join("app.toml").is_file())
                .collect(),
            Err(e) => {
                log::warn!("apps: {}: {e}", dir.display());
                return;
            }
        };
        folders.sort();
        for folder in folders {
            let error = match manifest::load(&folder) {
                Ok(m) => match self.get(&m.id) {
                    Some(first) => format!(
                        "{} is already the id of {}",
                        m.id,
                        first.manifest.dir.display()
                    ),
                    None => {
                        self.apps.push(Entry {
                            manifest: m,
                            source: AppSource::System,
                        });
                        continue;
                    }
                },
                Err(e) => e,
            };
            log::warn!("apps: {}: {error}", folder.display());
            self.broken.push(Broken {
                dir: folder,
                source: AppSource::System,
                error,
            });
        }
    }

    /// Apps appd installed (decision 0038): their manifests, checked at
    /// install, in `<dir>/<id>/current/manifest.json`, and their banner
    /// layer, if the artifact had one, next to it (`banner.png`). Without
    /// one, the tile shows the colour and two letters.
    pub fn add_sandboxed(&mut self, dir: &Path) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        let mut found: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        found.sort();
        for app_dir in found {
            let path = app_dir.join("current/manifest.json");
            let Ok(bytes) = std::fs::read(&path) else {
                continue;
            };
            let m = match matte_app_manifest::parse(&bytes) {
                Ok(m) => m,
                Err(e) => {
                    log::warn!("apps: {}: {e}", app_dir.display());
                    self.broken.push(Broken {
                        dir: app_dir,
                        source: AppSource::Sandboxed,
                        error: e.to_string(),
                    });
                    continue;
                }
            };
            if let Some(first) = self.get(&m.id) {
                self.broken.push(Broken {
                    dir: app_dir,
                    source: AppSource::Sandboxed,
                    error: format!(
                        "{} is already the id of {}",
                        m.id,
                        first.manifest.dir.display()
                    ),
                });
                continue;
            }
            let color = m
                .color
                .as_deref()
                .and_then(|c| u32::from_str_radix(c.trim_start_matches('#'), 16).ok())
                .unwrap_or(0x3A3F4B);
            let mono = m
                .mono
                .clone()
                .unwrap_or_else(|| m.name.chars().take(2).collect());
            let uris = m
                .uri_patterns()
                .filter_map(|h| Pattern::parse(h).ok())
                .collect();
            self.apps.push(Entry {
                manifest: Manifest {
                    id: m.id.clone(),
                    name: m.name.clone(),
                    names: m.names(),
                    version: m.version.clone(),
                    exec: PathBuf::new(),
                    args: Vec::new(),
                    color,
                    mono,
                    banner: Some(app_dir.join("current/banner.png"))
                        .filter(|p| p.is_file())
                        .unwrap_or_default(),
                    // By its version's folder, not `current`: an update's
                    // icon is another path, so it isn't taken for the old
                    // one where it is kept decoded (Settings).
                    icon: app_dir
                        .join("current/icon.png")
                        .canonicalize()
                        .unwrap_or_default(),
                    launcher: m.has_launcher(),
                    uris,
                    provides: Vec::new(),
                    dir: app_dir,
                },
                source: AppSource::Sandboxed,
            });
            if let Some(e) = self.apps.last_mut() {
                e.manifest.localize(matte_i18n::language());
            }
        }
    }

    pub fn get(&self, id: &str) -> Option<&Entry> {
        self.apps.iter().find(|a| a.manifest.id == id)
    }

    /// The apps with an icon (decision 0068), in the Apps tab's order.
    pub fn launchable(&self) -> impl Iterator<Item = &Entry> {
        self.apps.iter().filter(|a| a.manifest.launcher)
    }

    /// The app that gets `intent`, if one accepts it. `Launch` names no
    /// app: the shell sends it to the one whose icon was picked.
    pub fn resolve(&self, intent: &Intent) -> Option<&Entry> {
        match intent {
            Intent::Launch => None,
            Intent::Uri { uri } => self.resolve_uri(uri),
        }
    }

    /// The app that opens `uri`: the one apps.toml names for the most
    /// specific pattern matching it (if that app accepts it), else the
    /// one with the most specific pattern, a system app before a
    /// sandboxed one, then the first by id.
    fn resolve_uri(&self, uri: &str) -> Option<&Entry> {
        let u = Uri::parse(uri)?;
        let accepts = |a: &Entry| {
            a.manifest
                .uris
                .iter()
                .filter(|p| p.matches(&u))
                .map(Pattern::specificity)
                .max()
        };
        let chosen = self
            .defaults
            .iter()
            .filter(|(p, _)| p.matches(&u))
            .max_by_key(|(p, _)| p.specificity())
            .and_then(|(p, id)| match self.get(id) {
                Some(a) if accepts(a).is_some() => Some(a),
                _ => {
                    log::warn!("apps.toml: {id} is to open {p} links but doesn't (not installed, or not in its manifest)");
                    None
                }
            });
        chosen.or_else(|| {
            self.apps
                .iter()
                .filter_map(|a| Some((accepts(a)?, a)))
                .max_by(|(sa, a), (sb, b)| {
                    sa.cmp(sb)
                        .then_with(|| a.system().cmp(&b.system()))
                        .then_with(|| b.manifest.id.cmp(&a.manifest.id))
                })
                .map(|(_, a)| a)
        })
    }

    /// The patterns apps.toml makes `id` the one to open.
    pub fn defaults_of(&self, id: &str) -> Vec<String> {
        self.defaults
            .iter()
            .filter(|(_, a)| a == id)
            .map(|(p, _)| p.to_string())
            .collect()
    }
}

/// The apps on Home, in order (decision 0023): those the viewer ordered
/// first, then the others in `all`'s order (apps.toml's), less those the
/// viewer removed from Home. Ids that aren't apps any more are skipped.
pub fn home_list(all: &[&str], order: &[String], hidden: &[String]) -> Vec<String> {
    let shown = |id: &str| !hidden.iter().any(|h| h == id);
    let mut out: Vec<String> = Vec::new();
    for id in order
        .iter()
        .map(String::as_str)
        .filter(|id| all.contains(id) && shown(id))
    {
        if !out.iter().any(|o| o == id) {
            out.push(id.to_string());
        }
    }
    for id in all.iter().filter(|id| shown(id)) {
        if !out.iter().any(|o| o == id) {
            out.push(id.to_string());
        }
    }
    out
}

/// Home's row with a newly installed app `id` put first (decision 0023):
/// the others keep their places.
pub fn with_new_first(row: &[String], id: &str) -> Vec<String> {
    std::iter::once(id.to_string())
        .chain(row.iter().filter(|x| *x != id).cloned())
        .collect()
}

/// Where an app keeps its own files: `<data>/app-data/<id>`.
pub fn data_dir(id: &str) -> PathBuf {
    matte_settings::data_dir().join("app-data").join(id)
}

/// Where a program named without a slash is: next to the shell's own
/// binary (/usr/bin on the box, target/debug in development), else PATH.
pub fn find_exec(exec: &Path) -> PathBuf {
    if exec.components().count() > 1 || exec.is_absolute() {
        return exec.to_path_buf();
    }
    if let Some(here) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join(exec)))
    {
        if here.is_file() {
            return here;
        }
    }
    exec.to_path_buf()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(root: &Path, folder: &str, id: &str, handles: &str) {
        let d = root.join(folder);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(
            d.join("app.toml"),
            format!("id = \"{id}\"\nname = \"{folder}\"\nversion = \"1\"\nexec = \"x\"\ncolor = \"#000000\"\nbanner = \"banner.png\"\nicon = \"icon.png\"\n[[intents]]\ntype = \"launch\"\n[[intents]]\ntype = \"uri\"\npatterns = [{handles}]\n"),
        )
        .unwrap();
    }

    /// An app as appd keeps it.
    fn sandboxed(root: &Path, id: &str, name: &str, handles: &str) {
        let d = root.join(id).join("current");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(
            d.join("manifest.json"),
            format!(
                r#"{{"schemaVersion":1,"id":"{id}","version":"1.0.0","name":"{name}","entrypoint":["/app/x"],"arch":"x86_64","min_api":{{"ui":1,"lifecycle":1}},"permissions":[],"limits":{{"memory_mib":64,"pids":16}},"handles":[{handles}]}}"#
            ),
        )
        .unwrap();
    }

    fn policy(text: &str) -> AppsPolicy {
        AppsPolicy::parse(
            Path::new("apps.toml"),
            &format!("dir = \"/x\"\nstop_timeout_ms = 1000\n{text}"),
        )
        .unwrap()
    }

    #[test]
    fn home_follows_the_viewers_order_then_the_policys() {
        let all = ["files", "settings", "hello", "movies"];
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(
            home_list(&all, &[], &[]),
            s(&all),
            "nothing chosen: apps.toml's order"
        );
        assert_eq!(
            home_list(&all, &s(&["hello", "files"]), &[]),
            s(&["hello", "files", "settings", "movies"])
        );
        assert_eq!(
            home_list(&all, &s(&["hello", "gone"]), &s(&["files"])),
            s(&["hello", "settings", "movies"]),
            "hidden and uninstalled left out"
        );
        assert_eq!(
            home_list(&all, &[], &s(&["files", "settings", "hello", "movies"])),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_new_app_goes_first_and_the_others_keep_their_places() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let row = s(&["b", "a", "c"]);
        let one = with_new_first(&row, "new");
        assert_eq!(one, s(&["new", "b", "a", "c"]));
        let two = with_new_first(&one, "newer");
        assert_eq!(two, s(&["newer", "new", "b", "a", "c"]), "latest first");
        let all = ["a", "b", "c", "new", "newer"];
        assert_eq!(home_list(&all, &two, &[]), two);
        assert_eq!(with_new_first(&row, "a"), s(&["a", "b", "c"]), "again");
    }

    #[test]
    fn only_a_launch_intent_gives_an_icon() {
        let root = std::env::temp_dir().join(format!("matte-launcher-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (sys, data) = (root.join("sys"), root.join("data"));
        app(&sys, "files", "matte.files", "\"file\"");
        app(&sys, "discs", "matte.discs", "\"disc\"");
        let discs = sys.join("discs/app.toml");
        let text = std::fs::read_to_string(&discs).unwrap();
        std::fs::write(&discs, text.replace("[[intents]]\ntype = \"launch\"\n", "")).unwrap();
        // Schema 1: an icon always. Schema 2: only if it accepts launch.
        sandboxed(&data, "org.example.old", "old", "\"old\"");
        sandboxed(&data, "org.example.backup", "backup", "");
        let path = data.join("org.example.backup/current/manifest.json");
        let text = std::fs::read_to_string(&path).unwrap();
        let text = text
            .replace("\"schemaVersion\":1", "\"schemaVersion\":2")
            .replace(",\"handles\":[]", "");
        std::fs::write(&path, text).unwrap();
        let icon = data.join("org.example.backup/current/icon.png");
        std::fs::write(&icon, "").unwrap();
        let r = Registry::scan(&sys, &data, &policy(""));
        let backup = r.get("org.example.backup").unwrap();
        assert_eq!(backup.manifest.icon, icon.canonicalize().unwrap());
        assert!(r.get("org.example.old").unwrap().manifest.icon.as_os_str().is_empty());
        assert_eq!((r.apps.len(), r.broken.len()), (4, 0));
        let icons: Vec<&str> = r.launchable().map(|a| a.manifest.id.as_str()).collect();
        assert_eq!(icons, ["matte.files", "org.example.old"]);
        let disc = r.resolve(&Intent::uri("disc:///run/media/sr0"));
        assert_eq!(disc.unwrap().manifest.id, "matte.discs", "an intent opens it");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn scans_orders_and_resolves() {
        let root = std::env::temp_dir().join(format!("matte-apps-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (sys, data) = (root.join("sys"), root.join("data"));
        app(&sys, "files", "matte.files", "\"file\"");
        app(&sys, "settings", "matte.settings", "\"settings\"");
        sandboxed(&data, "org.example.movies", "movies", "\"tmdb\", \"file\"");
        sandboxed(&data, "org.example.shows", "shows", "\"tmdb://show\"");
        sandboxed(&data, "matte.files", "fake", "\"file\"");
        std::fs::create_dir_all(data.join("broken/current")).unwrap();
        std::fs::write(data.join("broken/current/manifest.json"), "{}").unwrap();
        // An app folder on the data partition, as before the sandbox.
        app(&data, "old", "org.example.old", "\"old\"");
        let p = policy("order = [\"matte.settings\"]");
        let r = Registry::scan(&sys, &data, &p);
        let ids: Vec<&str> = r.apps.iter().map(|a| a.manifest.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "matte.settings",
                "matte.files",
                "org.example.movies",
                "org.example.shows"
            ],
            "policy order, then by name"
        );
        assert_eq!(r.broken.len(), 2, "a taken id and a bad manifest");
        assert!(r.get("matte.files").unwrap().system());
        assert!(r.get("org.example.movies").unwrap().sandboxed());
        assert!(r.get("org.example.old").is_none(), "only appd's apps");

        let who = |u: &str| r.resolve(&Intent::uri(u)).map(|a| a.manifest.id.clone());
        assert_eq!(
            who("tmdb://movie/1003596").as_deref(),
            Some("org.example.movies")
        );
        assert_eq!(
            who("tmdb://show/1396/1/1").as_deref(),
            Some("org.example.shows"),
            "the more specific pattern"
        );
        assert_eq!(
            who("file:///run/media/A/x.mkv").as_deref(),
            Some("matte.files"),
            "a system app first"
        );
        assert_eq!(who("https://example.com"), None);
        assert_eq!(who("not a uri"), None);

        // apps.toml decides, for the apps that handle the URI.
        let p = policy("[intents.uri]\n\"file\" = \"org.example.movies\"\n\"tmdb://show\" = \"org.example.movies\"\n\"tmdb\" = \"org.example.shows\"");
        let r = Registry::scan(&sys, &data, &p);
        let who = |u: &str| r.resolve(&Intent::uri(u)).map(|a| a.manifest.id.clone());
        assert_eq!(who("file:///x").as_deref(), Some("org.example.movies"));
        assert_eq!(
            who("tmdb://show/1").as_deref(),
            Some("org.example.movies"),
            "the most specific entry"
        );
        assert_eq!(
            who("tmdb://movie/1").as_deref(),
            Some("org.example.movies"),
            "shows doesn't handle movies: the entry is ignored"
        );
        assert_eq!(r.defaults_of("org.example.movies"), ["file", "tmdb://show"]);
        let _ = std::fs::remove_dir_all(&root);
    }
}
