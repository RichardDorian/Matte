//! Build-script helper for Matte apps (docs/apps/building.md).
//!
//! In the app's `build.rs`:
//!
//! ```no_run
//! fn main() {
//!     matte_app_build::compile("ui/main.slint");
//! }
//! ```
//!
//! and in its `.slint` files the system's design system, the same the
//! shell draws with:
//!
//! ```slint,ignore
//! import { Theme, Icons } from "@matte/theme.slint";
//! import { ListRow, NavItem } from "@matte/components.slint";
//! ```

use std::collections::HashMap;
use std::path::PathBuf;

/// Where the design system's `.slint` files are.
pub fn design_system_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../app/ui")
}

/// The catalogues, `po/<language>.po`: the system's (docs/i18n-plan.md),
/// or an app's own with `MATTE_PO_DIR`, which `matte-i18n` reads too
/// (docs/apps/translating.md).
pub fn po_dir() -> PathBuf {
    println!("cargo:rerun-if-env-changed=MATTE_PO_DIR");
    std::env::var_os("MATTE_PO_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../po"))
}

/// The configuration apps (and the shell) compile their UI with: the
/// design system as `@matte`, the style its components expect, and the
/// system's translations of its `@tr` text built in. `@tr` has no
/// default context, so a text is one entry whether Slint or Rust shows
/// it.
pub fn config() -> slint_build::CompilerConfiguration {
    let libs = HashMap::from([("matte".to_string(), design_system_dir())]);
    let config = slint_build::CompilerConfiguration::new()
        .with_style("fluent".into())
        .with_library_paths(libs)
        .with_default_translation_context(slint_build::DefaultTranslationContext::None);
    match bundle_translations() {
        Some(dir) => config.with_bundled_translations(dir),
        None => config,
    }
}

/// Lay the catalogues out the way Slint reads them,
/// `<OUT_DIR>/translations/<language>/LC_MESSAGES/<crate>.po`: Slint
/// bundles the strings this crate's `.slint` files use, from the
/// system's one catalogue per language. `None` outside a build script,
/// or with no catalogue.
fn bundle_translations() -> Option<PathBuf> {
    let out = PathBuf::from(std::env::var_os("OUT_DIR")?).join("translations");
    let package = std::env::var("CARGO_PKG_NAME").ok()?;
    let src = po_dir();
    println!("cargo:rerun-if-changed={}", src.display());
    let mut any = false;
    for entry in std::fs::read_dir(&src).ok()?.flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|x| x != "po") {
            continue;
        }
        let Some(tag) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let dir = out.join(tag).join("LC_MESSAGES");
        let text = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        write_if_changed(&dir.join(format!("{package}.po")), &text);
        any = true;
    }
    // The pseudo-language, made from the template: the English text
    // accented and longer, to see text not marked and labels cut.
    let template = src.join("matte.pot");
    if let Ok(pot) = rspolib::pofile(template.as_path()) {
        let dir = out.join(matte_i18n::PSEUDO).join("LC_MESSAGES");
        write_if_changed(&dir.join(format!("{package}.po")), pseudo_po(&pot).as_bytes());
        any = true;
    }
    any.then_some(out)
}

/// A catalogue translating every entry of `pot` into the pseudo-language.
fn pseudo_po(pot: &rspolib::POFile) -> String {
    let q = |s: &str| {
        let s = s
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('\n', "\\n")
            .replace('\t', "\\t");
        format!("\"{s}\"")
    };
    let mut out = String::from(
        "msgid \"\"\nmsgstr \"\"\n\"Language: en-XA\\n\"\n\"Content-Type: text/plain; charset=UTF-8\\n\"\n\"Plural-Forms: nplurals=2; plural=(n != 1);\\n\"\n",
    );
    for e in &pot.entries {
        out.push('\n');
        if let Some(ctx) = &e.msgctxt {
            out.push_str(&format!("msgctxt {}\n", q(ctx)));
        }
        out.push_str(&format!("msgid {}\n", q(&e.msgid)));
        match &e.msgid_plural {
            Some(many) => {
                out.push_str(&format!("msgid_plural {}\n", q(many)));
                out.push_str(&format!("msgstr[0] {}\n", q(&matte_i18n::pseudo_text(&e.msgid))));
                out.push_str(&format!("msgstr[1] {}\n", q(&matte_i18n::pseudo_text(many))));
            }
            None => out.push_str(&format!("msgstr {}\n", q(&matte_i18n::pseudo_text(&e.msgid)))),
        }
    }
    out
}

/// Write `bytes` to `path` unless it holds them already: Slint asks
/// Cargo to watch the folder, and a file written anew on each build
/// would run the build script again each time.
fn write_if_changed(path: &std::path::Path, bytes: &[u8]) {
    if std::fs::read(path).is_ok_and(|old| old == bytes) {
        return;
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
    }
    std::fs::write(path, bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
}

/// Compile `path` (relative to the crate) for `slint::include_modules!()`.
/// Panics with the compiler's message if it doesn't compile.
pub fn compile(path: &str) {
    slint_build::compile_with_config(path, config())
        .unwrap_or_else(|e| panic!("compiling {path}: {e}"));
    println!("cargo:rerun-if-changed={}", design_system_dir().display());
}
