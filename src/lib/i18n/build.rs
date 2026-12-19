//! Compile the system's catalogues (`po/<language>.po` at the top of the
//! repository) into tables the crate searches at run time: nothing is read
//! from the disk on the box.

use rspolib::prelude::*;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

fn main() {
    let dir = po_dir();
    println!("cargo:rerun-if-changed={}", dir.display());
    println!("cargo:rerun-if-env-changed=MATTE_PO_DIR");

    let mut out = String::from("pub(crate) static CATALOGUES: &[Catalogue] = &[\n");
    for (tag, path) in catalogues(&dir) {
        println!("cargo:rerun-if-changed={}", path.display());
        let file = rspolib::pofile(path.as_path())
            .unwrap_or_else(|e| panic!("reading {}: {e}", path.display()));
        let plural = file
            .metadata
            .get("Plural-Forms")
            .and_then(|h| {
                h.split(';').find_map(|part| {
                    let (k, v) = part.split_once('=')?;
                    (k.trim() == "plural").then(|| v.trim().to_string())
                })
            })
            .unwrap_or_else(|| "n != 1".into());
        let mut entries: Vec<(String, String, Vec<String>)> = file
            .entries
            .iter()
            .filter(|e| e.translated())
            .map(|e| {
                let forms = match &e.msgstr {
                    Some(s) if e.msgid_plural.is_none() => vec![s.clone()],
                    _ => e.msgstr_plural.clone(),
                };
                (
                    e.msgctxt.clone().unwrap_or_default(),
                    e.msgid.clone(),
                    forms,
                )
            })
            .collect();
        // Searched by (context, text): sorted, and each pair once.
        entries.sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
        entries.dedup_by(|a, b| a.0 == b.0 && a.1 == b.1);

        writeln!(
            out,
            "    Catalogue {{ tag: {tag:?}, plural: {plural:?}, entries: &["
        )
        .unwrap();
        for (ctx, id, forms) in &entries {
            writeln!(out, "        ({ctx:?}, {id:?}, &{forms:?}),").unwrap();
        }
        out.push_str("    ] },\n");
    }
    out.push_str("];\n");
    let dest = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("catalogues.rs");
    std::fs::write(dest, out).unwrap();
}

/// The catalogues' folder: `MATTE_PO_DIR`, for tests and apps built
/// elsewhere, else the repository's `po/`.
fn po_dir() -> PathBuf {
    std::env::var_os("MATTE_PO_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../../po")
        })
}

/// Each `<tag>.po` in `dir`, sorted by tag: the same order on every
/// machine, for reproducible builds.
fn catalogues(dir: &Path) -> Vec<(String, PathBuf)> {
    let Ok(read) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found: Vec<_> = read
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "po"))
        .filter_map(|p| Some((p.file_stem()?.to_str()?.to_string(), p)))
        .collect();
    found.sort();
    found
}
