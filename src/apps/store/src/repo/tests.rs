use super::*;

const RAW: &str = "https://raw.githubusercontent.com";

#[test]
fn locates_what_was_typed() {
    let main = format!("{RAW}/DimMarr/tvos-jellyfin/HEAD/matte-repo.toml");
    assert_eq!(locate("DimMarr/tvos-jellyfin"), Ok(main.clone()));
    assert_eq!(
        locate(" https://github.com/DimMarr/tvos-jellyfin "),
        Ok(main.clone())
    );
    assert_eq!(
        locate("https://www.github.com/DimMarr/tvos-jellyfin.git"),
        Ok(main)
    );
    assert_eq!(
        locate("o/r@v1.0"),
        Ok(format!("{RAW}/o/r/v1.0/matte-repo.toml"))
    );
    assert_eq!(
        locate("https://github.com/o/r/tree/feat/x"),
        Ok(format!("{RAW}/o/r/feat/x/matte-repo.toml"))
    );
    assert_eq!(
        locate("https://apps.example.org/tv/repo.toml"),
        Ok("https://apps.example.org/tv/repo.toml".into())
    );
    for bad in [
        "tvos-jellyfin",
        "http://example.org/r.toml",
        "../etc/passwd",
        "o/r@../x",
        "o/r@",
        "o r/x",
    ] {
        assert!(locate(bad).is_err(), "{bad}");
    }
}

fn system() -> HashSet<String> {
    ["matte.files".to_string()].into()
}

const URL: &str = "https://raw.githubusercontent.com/o/apps/HEAD/matte-repo.toml";

#[test]
fn reads_the_official_repository() {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../matte-repo.toml"
    ))
    .unwrap();
    let i = parse(URL, &text, &system()).unwrap();
    assert_eq!(i.name, "Matte");
    // Entries still published as packages only are left out.
    assert!(
        i.skipped.iter().all(|s| s.contains("packages")),
        "{:?}",
        i.skipped
    );
    let j = i
        .apps
        .iter()
        .find(|a| a.id == "dev.dimmarr.jellyfin")
        .expect("Jellyfin is listed");
    assert!(matches!(&j.source, Source::Oci(r) if r.starts_with("ghcr.io/dimmarr/")));
    let e = i
        .apps
        .iter()
        .find(|a| a.id == "dev.ghadisaab.encore")
        .expect("Encore is listed");
    assert_eq!(e.source, Source::Oci("ghcr.io/ghadisaab/encore".into()));
    let c = i
        .apps
        .iter()
        .find(|a| a.id == "dev.ghadisaab.cobalt")
        .expect("Cobalt is listed");
    assert_eq!(c.source, Source::Oci("ghcr.io/ghadisaab/matte-cobalt".into()));
}

#[test]
fn reads_the_documented_example() {
    let text = r##"
format = 2
name = "Matte Community"
description = "Apps from the community."
homepage = "https://github.com/example/tvos-apps"

[[apps]]
id = "org.example.hello"
oci = "ghcr.io/example/hello"
keys = [{ id = "k", pem = """
-----BEGIN PUBLIC KEY-----
x
-----END PUBLIC KEY-----
""" }]
name = "Hello"
summary = "Says hello."
description = "Longer text for the detail screen."
color = "#6A4BC4"
icon = "icons/hello.png"
screenshots = ["shots/hello-1.png", "https://cdn.example.org/2.png"]
categories = ["tools"]
channel = "prerelease"
min_os = "0.4"

[apps.translations.fr]
summary = "Dit bonjour."
"##;
    let i = parse(URL, text, &system()).unwrap();
    let a = &i.apps[0];
    // French: what it translates, the rest as written.
    let mut fr = a.clone();
    fr.localize("fr");
    assert_eq!((fr.name.as_str(), fr.summary.as_str()), ("Hello", "Dit bonjour."));
    fr.localize("de");
    assert_eq!(fr.summary, "Says hello.");
    assert_eq!(
        (a.mono.as_str(), a.prerelease, a.min_os.as_deref()),
        ("He", true, Some("0.4"))
    );
    assert_eq!(
        a.icon.as_deref(),
        Some("https://raw.githubusercontent.com/o/apps/HEAD/icons/hello.png")
    );
    assert_eq!(a.screenshots[1], "https://cdn.example.org/2.png");
}

#[test]
fn reads_oci_entries_in_format_2() {
    let key = "keys = [{ id = \"k\", pem = \"\"\"\n-----BEGIN PUBLIC KEY-----\nx\n-----END PUBLIC KEY-----\n\"\"\" }]";
    let entry = |id: &str, extra: &str| {
        format!("[[apps]]\nid = \"{id}\"\nname = \"N\"\nsummary = \"\"\ncolor = \"#000000\"\n{extra}\n")
    };
    let text = format!(
        "format = 2\nname = \"R\"\n{}{}{}{}{}{}",
        entry("oci", &format!("oci = \"ghcr.io/o/app\"\n{key}")),
        entry("gh", "source = \"github:o/r\""),
        entry("nokeys", "oci = \"ghcr.io/o/a\""),
        entry(
            "both",
            &format!("source = \"github:o/r\"\noci = \"ghcr.io/o/a\"\n{key}")
        ),
        entry("tagged", &format!("oci = \"ghcr.io/o/a:1.0\"\n{key}")),
        entry("ghkeys", &format!("source = \"github:o/r\"\n{key}")),
    );
    let i = parse(URL, &text, &system()).unwrap();
    let installable: Vec<_> = i
        .apps
        .iter()
        .filter(|a| matches!(a.source, Source::Oci(_)))
        .map(|a| (a.id.as_str(), a.source.clone()))
        .collect();
    assert_eq!(installable, [("oci", Source::Oci("ghcr.io/o/app".into()))]);
    // The others are shown all the same, with why they can't be.
    let why = |id: &str| match &i.apps.iter().find(|a| a.id == id).unwrap().source {
        Source::Unavailable(w) => w.clone(),
        s => panic!("{id}: {s:?}"),
    };
    assert!(why("gh").contains("old package"));
    // Its reason only with error details on (decision 0062): off in tests.
    assert!(why("nokeys").contains("lists it wrong"));
    assert_eq!(i.skipped.len(), 5, "{:?}", i.skipped);
    assert!(i.skipped.iter().any(|s| s.contains("packages")));
    // Format 1 has no oci.
    let old = format!(
        "format = 1\nname = \"R\"\n{}",
        entry("oci", &format!("oci = \"ghcr.io/o/app\"\n{key}"))
    );
    assert!(parse(URL, &old, &system()).unwrap().skipped[0].contains("format = 2"));
    for good in [
        "ghcr.io/o/a",
        "localhost.lan:5000/a/b/c",
        "registry.example.org/a_b",
    ] {
        assert!(oci_repository(good), "{good}");
    }
    for bad in [
        "ghcr.io",
        "o/a",
        "ghcr.io/O/a",
        "ghcr.io/o/a:1",
        "ghcr.io/o/a@sha256:x",
        "ghcr.io//a",
        "ghcr.io:/a",
    ] {
        assert!(!oci_repository(bad), "{bad}");
    }
}

#[test]
fn a_bad_entry_is_skipped_a_bad_header_fails() {
    let key = "keys = [{ id = \"k\", pem = \"\"\"\n-----BEGIN PUBLIC KEY-----\nx\n-----END PUBLIC KEY-----\n\"\"\" }]";
    let entry = |id: &str, extra: &str| {
        format!("[[apps]]\nid = \"{id}\"\noci = \"ghcr.io/o/{}\"\n{key}\nname = \"N\"\nsummary = \"\"\ncolor = \"#000000\"\n{extra}\n", id.to_lowercase())
    };
    let text = format!(
        "format = 2\nname = \"R\"\n{}{}{}{}{}{}{}{}",
        entry("good", ""),
        entry("good", ""),
        entry("matte.files", ""),
        entry("Bad.Id", ""),
        entry("cat", "categories = [\"news\"]"),
        entry("pic", "icon = \"../secret.png\""),
        entry("typo", "colour = \"#000000\""),
        "[[apps]]\nid = \"src\"\nsource = \"gitlab:o/r\"\nname = \"N\"\nsummary = \"\"\ncolor = \"#000000\"\n",
    );
    let i = parse(URL, &text, &system()).unwrap();
    assert_eq!(
        i.apps
            .iter()
            .filter(|a| matches!(a.source, Source::Oci(_)))
            .map(|a| a.id.as_str())
            .collect::<Vec<_>>(),
        ["good"]
    );
    // Shown, but not installable: those with an id of their own; not
    // the second "good", the system app's id or a bad id.
    assert_eq!(
        i.apps.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
        ["good", "cat", "pic", "typo", "src"]
    );
    let pic = i.apps.iter().find(|a| a.id == "pic").unwrap();
    assert_eq!(pic.icon, None, "its bad picture left out");
    assert_eq!(i.skipped.len(), 7, "{:?}", i.skipped);
    assert!(i.skipped[1].contains("system app"));

    assert!(
        parse(URL, "format = 3\nname = \"R\"\nwhatever = 1", &system())
            .unwrap_err()
            .contains("update Matte")
    );
    assert!(parse(URL, "name = \"R\"", &system()).is_err());
    assert!(
        parse(URL, "format = 1\nname = \"R\"\nextra = 1", &system()).is_err(),
        "an unknown key in the header"
    );
    assert!(parse(URL, "<html>", &system()).is_err());
    assert!(
        parse(URL, "format = 1\nname = \"R\"", &system())
            .unwrap()
            .apps
            .is_empty(),
        "no apps: empty"
    );
}

#[test]
fn compares_versions() {
    assert!(older("0.3.9", "0.4"));
    assert!(!older("0.4", "0.4.0"));
    assert!(!older("1.0.0", "0.9"));
    assert!(older("v0.1.0", "0.1.1-beta.1"));
    assert!(!older("x", "1"));
}
