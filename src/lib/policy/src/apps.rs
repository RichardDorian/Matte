//! apps.toml and store.toml: where apps are, their order, the URIs they open by default, and the App Store's repositories.

use super::*;

/// Which apps the system knows, where they show, and which one opens a URI
/// several apps handle (decision 0022).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppsPolicy {
    /// The folder of the system's apps: one folder per app, with its
    /// `app.toml`. Every other app is appd's (decision 0038).
    pub dir: PathBuf,
    /// Home and All apps show these apps first, in this order; any other
    /// app after them, by name.
    #[serde(default)]
    pub order: Vec<String>,
    /// Which app an intent goes to when several accept it (decision 0068).
    #[serde(default)]
    pub intents: IntentsPolicy,
    /// How long a stopped app has to exit before it is killed, in ms.
    pub stop_timeout_ms: u64,
    /// Apps that draw with the CPU even when the shell draws with the GPU
    /// (decision 0044): an OpenGL context costs each app memory.
    #[serde(default)]
    pub software_renderer: Vec<String>,
    /// When the system empties the apps' caches (decision 0031).
    #[serde(default)]
    pub cache: CachePolicy,
}

/// The app chosen for an intent several apps accept, by type of intent.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IntentsPolicy {
    /// The app that opens URIs matching a pattern (`scheme` or
    /// `scheme://host[/path]`). Without an entry, the app with the most
    /// specific pattern wins, then a system app, then the first by id.
    #[serde(default)]
    pub uri: std::collections::BTreeMap<String, String>,
}

/// When the system empties the apps' caches (`CacheStorage`, decision
/// 0031): the least recently used values first.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CachePolicy {
    /// Emptied when the data partition has less than this free (MiB)…
    pub min_free_mb: u64,
    /// …until it has this much.
    pub target_free_mb: u64,
    /// The most one app's cache may hold (MiB); 0: no limit.
    pub max_per_app_mb: u64,
    /// How often the system looks, in seconds.
    pub check_secs: u64,
}

impl Default for CachePolicy {
    fn default() -> Self {
        Self {
            min_free_mb: 512,
            target_free_mb: 1024,
            max_per_app_mb: 1024,
            check_secs: 300,
        }
    }
}

impl AppsPolicy {
    pub fn load() -> Result<Self> {
        Self::load_from(&policy_dir().join("apps.toml"))
    }

    pub fn load_from(path: &Path) -> Result<Self> {
        let p: Self = load(path)?;
        p.validate(path)?;
        Ok(p)
    }

    pub fn parse(path: &Path, text: &str) -> Result<Self> {
        let p: Self = parse(path, text)?;
        p.validate(path)?;
        Ok(p)
    }

    fn validate(&self, path: &Path) -> Result<()> {
        if !self.dir.is_absolute() {
            return Err(invalid(
                path,
                format!("{} is not an absolute path", self.dir.display()),
            ));
        }
        if let Some(p) = self
            .intents
            .uri
            .keys()
            .find(|p| p.is_empty() || p.contains(char::is_whitespace))
        {
            return Err(invalid(path, format!("bad URI pattern `{p}`")));
        }
        if !(100..=10_000).contains(&self.stop_timeout_ms) {
            return Err(invalid(
                path,
                "stop_timeout_ms must be between 100 and 10000",
            ));
        }
        let c = &self.cache;
        if c.target_free_mb < c.min_free_mb {
            return Err(invalid(
                path,
                "cache.target_free_mb must be at least cache.min_free_mb",
            ));
        }
        if !(10..=86_400).contains(&c.check_secs) {
            return Err(invalid(
                path,
                "cache.check_secs must be between 10 and 86400",
            ));
        }
        Ok(())
    }

    /// `dir`, or `$MATTE_APPS_DIR` in its place when set: desktop
    /// development runs the apps from the source tree.
    pub fn app_dir(&self) -> PathBuf {
        match std::env::var_os("MATTE_APPS_DIR") {
            Some(v) if !v.is_empty() => PathBuf::from(v),
            _ => self.dir.clone(),
        }
    }
}

/// store.toml: the repositories the App Store comes with (decision 0028,
/// docs/apps/repository.md). Each is `owner/repo` (its matte-repo.toml, on
/// its default branch), `owner/repo@ref`, or an https URL; the ones the
/// viewer adds are the store's own data.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StorePolicy {
    #[serde(default)]
    pub repositories: Vec<String>,
}

impl StorePolicy {
    pub fn load() -> Result<Self> {
        Self::load_from(&policy_dir().join("store.toml"))
    }

    pub fn load_from(path: &Path) -> Result<Self> {
        load(path)
    }
}
