//! A system app's manifest, `app.toml`, next to its pictures
//! (docs/apps/manifest.md). Sandboxed apps have a JSON one
//! (`matte-app-manifest`).
//!
//! ```toml
//! id = "matte.files"
//! name = "Files"
//! version = "0.1.0"
//! exec = "matte-files"
//! color = "#1E7A50"
//! banner = "banner.png"
//! icon = "icon.png"
//!
//! [[intents]]
//! type = "launch"
//!
//! [[intents]]
//! type = "uri"
//! patterns = ["file"]
//! ```

use crate::uri::Pattern;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The manifest as written.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    id: String,
    name: String,
    version: String,
    exec: String,
    #[serde(default)]
    args: Vec<String>,
    color: String,
    #[serde(default)]
    mono: Option<String>,
    /// The square picture.
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    banner: Option<String>,
    #[serde(default)]
    intents: Vec<RawIntent>,
    #[serde(default)]
    provides: Vec<String>,
    /// `[translations.fr] name = "Fichiers"`.
    #[serde(default)]
    translations: BTreeMap<String, RawTranslation>,
}

/// `[[intents]] type = "uri" patterns = ["file"]`. (`Launch {}`: serde
/// refuses unknown keys in a struct variant only.)
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", deny_unknown_fields)]
enum RawIntent {
    Launch {},
    Uri { patterns: Vec<String> },
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTranslation {
    name: String,
}

/// What an app can offer the system besides its own screens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provides {
    /// Live channels and their guide, for the Live tab (decision 0034).
    LiveTv,
}

impl Provides {
    pub fn name(self) -> &'static str {
        match self {
            Provides::LiveTv => "live-tv",
        }
    }
}

/// A manifest that was read and checked.
#[derive(Debug, Clone, PartialEq)]
pub struct Manifest {
    /// Unique on the system: lowercase letters, digits, dots and dashes,
    /// reverse domain style ("org.example.player").
    pub id: String,
    /// On its tile and in Settings > System > Apps: in the viewer's language, if
    /// the app gives it ([`Manifest::localize`]).
    pub name: String,
    /// Its name by language (BCP 47 tags), and as written under "".
    pub names: BTreeMap<String, String>,
    pub version: String,
    /// The program, a name looked up next to the shell and in PATH, with
    /// its arguments. Empty for a sandboxed app: appd starts it.
    pub exec: PathBuf,
    pub args: Vec<String>,
    /// The tile's colour, 0xRRGGBB.
    pub color: u32,
    /// Two letters on the tile, on its colour, when its banner can't be
    /// shown ("Fi").
    pub mono: String,
    /// It accepts the `launch` intent: it has an icon on Home and in the
    /// Apps tab. Else only its other intents open it (decision 0068).
    pub launcher: bool,
    /// Its banner: a 16:9 picture filling its tile (Home, the Apps tab, the
    /// App Store) and shown while it starts, next to the manifest. Empty if
    /// it has none.
    pub banner: PathBuf,
    /// Its icon: a square picture, next to the manifest. Beside its toasts
    /// and notifications, and in Settings > System > Apps.
    pub icon: PathBuf,
    /// The URIs its `uri` intent accepts.
    pub uris: Vec<Pattern>,
    /// What it offers the system: `provides = ["live-tv"]`.
    pub provides: Vec<Provides>,
    /// The folder the manifest is in.
    pub dir: PathBuf,
}

/// Read `dir/app.toml`.
pub fn load(dir: &Path) -> Result<Manifest, String> {
    let path = dir.join("app.toml");
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse(dir, &text)
}

/// Check a manifest's text; `dir` is the folder it is in.
pub fn parse(dir: &Path, text: &str) -> Result<Manifest, String> {
    let raw: Raw = toml::from_str(text).map_err(|e| e.message().to_string())?;
    if raw.id.is_empty()
        || raw.id.len() > 64
        || !raw
            .id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '-')
        || raw.id.starts_with(['.', '-'])
    {
        return Err(format!(
            "id `{}`: lowercase letters, digits, dots and dashes only",
            raw.id
        ));
    }
    if raw.name.trim().is_empty() {
        return Err("name is empty".into());
    }
    let color = raw
        .color
        .strip_prefix('#')
        .filter(|h| h.len() == 6)
        .and_then(|h| u32::from_str_radix(h, 16).ok())
        .ok_or_else(|| format!("color `{}`: write it #RRGGBB", raw.color))?;
    // The system's apps are in /usr/bin, looked up in PATH.
    if raw.exec.is_empty() || raw.exec.contains('/') {
        return Err(format!("exec `{}`: a program's name, without a path", raw.exec));
    }
    let file = |key: &str, f: &str| {
        if f.is_empty() || f.contains("..") || Path::new(f).is_absolute() {
            Err(format!("{key} `{f}`: a file in the app's folder"))
        } else {
            Ok(dir.join(f))
        }
    };
    let mut launcher = false;
    let mut uris = Vec::new();
    for intent in &raw.intents {
        let twice = match intent {
            RawIntent::Launch {} => std::mem::replace(&mut launcher, true),
            RawIntent::Uri { patterns } => {
                if patterns.is_empty() {
                    return Err("intents: a `uri` intent needs patterns".into());
                }
                let twice = !uris.is_empty();
                for p in patterns {
                    uris.push(Pattern::parse(p)?);
                }
                twice
            }
        };
        if twice {
            return Err("intents: a type is listed twice".into());
        }
    }
    let banner = match raw.banner {
        Some(f) => file("banner", &f)?,
        None if launcher => {
            return Err(
                "banner: required with a `launch` intent, a 16:9 picture in the app's folder".into(),
            )
        }
        None => PathBuf::new(),
    };
    let icon = match raw.icon {
        // Not one of the design system's icons ("folder").
        Some(i) if !i.contains(['.', '/']) && !i.is_empty() => {
            return Err(format!(
                "icon `{i}`: a square picture in the app's folder (\"icon.png\")"
            ));
        }
        Some(i) => file("icon", &i)?,
        None => return Err("icon: required, a square picture in the app's folder".into()),
    };
    let provides = raw
        .provides
        .iter()
        .map(|p| match p.as_str() {
            "live-tv" => Ok(Provides::LiveTv),
            other => Err(format!("provides `{other}`: only \"live-tv\" exists")),
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mono = raw
        .mono
        .unwrap_or_else(|| raw.name.chars().take(2).collect());
    let mut names = BTreeMap::from([(String::new(), raw.name.clone())]);
    for (tag, t) in raw.translations {
        if !matte_i18n::is_tag(&tag) || t.name.trim().is_empty() {
            return Err(format!(
                "translations.{tag}: a language tag (\"fr\", \"pt-BR\") and a name"
            ));
        }
        names.insert(tag, t.name);
    }
    let mut m = Manifest {
        id: raw.id,
        name: raw.name,
        names,
        version: raw.version,
        exec: PathBuf::from(raw.exec),
        args: raw.args,
        color,
        mono,
        banner,
        icon,
        launcher,
        uris,
        provides,
        dir: dir.to_path_buf(),
    };
    m.localize(matte_i18n::language());
    Ok(m)
}

impl Manifest {
    /// Show it in `language`: its name there if it has one, else as
    /// written.
    pub fn localize(&mut self, language: &str) {
        if let Some(n) = matte_i18n::pick(&self.names, language).or_else(|| self.names.get("")) {
            self.name = n.clone();
        }
    }

    /// It publishes live channels (`provides = ["live-tv"]`).
    pub fn live_tv(&self) -> bool {
        self.provides.contains(&Provides::LiveTv)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: &str = r##"
id = "matte.files"
name = "Files"
version = "0.1.0"
exec = "matte-files"
color = "#1E7A50"
mono = "Fi"
banner = "banner.png"
icon = "icon.png"
[[intents]]
type = "launch"
[[intents]]
type = "uri"
patterns = ["file"]
"##;

    #[test]
    fn names_in_other_languages() {
        let text = format!("{FILES}\n[translations.fr]\nname = \"Fichiers\"\n");
        let mut m = parse(Path::new("/usr/share/matte/apps/files"), &text).unwrap();
        m.localize("fr-CA");
        assert_eq!(m.name, "Fichiers");
        m.localize("de");
        assert_eq!(m.name, "Files");
        let bad = format!("{FILES}\n[translations.french]\nname = \"Fichiers\"\n");
        assert!(parse(Path::new("/x"), &bad).is_err());
    }

    #[test]
    fn a_system_app() {
        let m = parse(Path::new("/usr/share/matte/apps/files"), FILES).unwrap();
        assert_eq!(m.id, "matte.files");
        assert_eq!(m.exec, Path::new("matte-files"), "looked up in PATH");
        assert_eq!(m.color, 0x1E7A50);
        assert!(m.launcher);
        assert_eq!(m.uris, vec![Pattern::parse("file").unwrap()]);
        let dir = Path::new("/usr/share/matte/apps/files");
        assert_eq!(m.banner, dir.join("banner.png"));
        assert_eq!(m.icon, dir.join("icon.png"));
    }

    #[test]
    fn an_app_without_a_launch_intent() {
        let dir = Path::new("/a");
        let text = FILES.replace("[[intents]]\ntype = \"launch\"\n", "");
        assert!(!parse(dir, &text).unwrap().launcher, "no icon unless asked");
        let m = parse(dir, &text.replace("banner = \"banner.png\"\n", "")).unwrap();
        assert!(m.banner.as_os_str().is_empty(), "nor a banner");
    }

    #[test]
    fn bad_intents_are_refused() {
        let dir = Path::new("/a");
        for (from, to) in [
            ("\"uri\"", "\"share\""),
            ("[\"file\"]", "[]"),
            ("patterns = [\"file\"]\n", ""),
            ("patterns = [\"file\"]\n", "patterns = [\"file\"]\nx = 1\n"),
        ] {
            assert!(parse(dir, &FILES.replace(from, to)).is_err(), "{to}");
        }
        let twice = format!("{FILES}[[intents]]\ntype = \"uri\"\npatterns = [\"x\"]\n");
        assert!(parse(dir, &twice).is_err());
        let twice = format!("{FILES}[[intents]]\ntype = \"launch\"\n");
        assert!(parse(dir, &twice).is_err());
        let extra = FILES.replace("\"launch\"\n", "\"launch\"\npatterns = [\"x\"]\n");
        assert!(parse(dir, &extra).is_err(), "launch has nothing else");
        for old in ["handles = [\"file\"]", "launcher = true"] {
            assert!(parse(dir, &format!("{old}\n{FILES}")).is_err(), "{old} is gone");
        }
    }

    #[test]
    fn a_banner_and_an_icon_are_required() {
        let dir = Path::new("/a");
        let e = parse(dir, &FILES.replace("banner = \"banner.png\"\n", "")).unwrap_err();
        assert!(e.contains("banner"), "{e}");
        for bad in ["../x.png", "/etc/x.png", ""] {
            let text = FILES.replace("\"banner.png\"", &format!("\"{bad}\""));
            assert!(parse(dir, &text).is_err(), "{bad}");
            let text = FILES.replace("\"icon.png\"", &format!("\"{bad}\""));
            assert!(parse(dir, &text).is_err(), "icon {bad}");
        }
        let e = parse(dir, &FILES.replace("icon = \"icon.png\"\n", "")).unwrap_err();
        assert!(e.contains("icon"), "{e}");
        // A design-system icon's name.
        let e = parse(dir, &FILES.replace("\"icon.png\"", "\"folder\"")).unwrap_err();
        assert!(e.contains("square picture"), "{e}");
    }

    #[test]
    fn the_program_is_a_name() {
        for bad in ["", "bin/files", "/usr/bin/sh", "../other/bin"] {
            let text = FILES.replace("matte-files", bad);
            assert!(parse(Path::new("/a"), &text).is_err(), "{bad}");
        }
    }

    #[test]
    fn refuses_what_it_cant_use() {
        let dir = Path::new("/a");
        assert!(
            parse(dir, &FILES.replace("matte.files", "Matte Files")).is_err(),
            "id"
        );
        assert!(
            parse(dir, &FILES.replace("#1E7A50", "green")).is_err(),
            "colour"
        );
        assert!(
            parse(dir, &FILES.replace("[\"file\"]", "[\"\"]")).is_err(),
            "pattern"
        );
        assert!(
            parse(dir, &format!("unknown = 1\n{FILES}")).is_err(),
            "unknown key"
        );
        let m = parse(dir, &FILES.replace("mono = \"Fi\"\n", "")).unwrap();
        assert_eq!(m.mono, "Fi", "the name's first letters");
    }

    #[test]
    fn a_channel_provider() {
        let dir = Path::new("/a");
        assert!(!parse(dir, FILES).unwrap().live_tv());
        let m = parse(dir, &format!("provides = [\"live-tv\"]\n{FILES}")).unwrap();
        assert!(m.live_tv());
        let e = parse(dir, &format!("provides = [\"radio\"]\n{FILES}")).unwrap_err();
        assert!(e.contains("radio"), "{e}");
    }
}
