use super::*;

const PLAN_EXAMPLE: &str = r#"{
  "schemaVersion": 1,
  "id": "com.example.player",
  "version": "1.4.2",
  "name": "Example Player",
  "entrypoint": ["/app/bin/player"],
  "env": { "RUST_LOG": "info" },
  "arch": "x86_64",
  "min_api": { "ui": 1, "storage": 1, "lifecycle": 1 },
  "permissions": [
    "ui",
    "storage.shared.media:ro"
  ],
  "limits": { "memory_mib": 256, "pids": 64 }
}"#;

fn with(key: &str, value: serde_json::Value) -> Vec<u8> {
    let mut v: serde_json::Value = serde_json::from_str(PLAN_EXAMPLE).unwrap();
    v[key] = value;
    serde_json::to_vec(&v).unwrap()
}

fn err(bytes: &[u8]) -> String {
    parse(bytes).unwrap_err().to_string()
}

#[test]
fn the_plans_example_parses() {
    let m = parse(PLAN_EXAMPLE.as_bytes()).unwrap();
    assert_eq!(m.id, "com.example.player");
    assert_eq!(m.version_numbers(), (1, 4, 2));
    assert_eq!(m.media_access(), Access::Read);
    assert_eq!(m.apis(), vec![Api::Ui, Api::Lifecycle, Api::Storage]);
    assert!(!m.network());
}

#[test]
fn round_trips() {
    let m = parse(PLAN_EXAMPLE.as_bytes()).unwrap();
    assert_eq!(parse(m.to_json().as_bytes()).unwrap(), m);
}

#[test]
fn unknown_keys_are_refused_everywhere() {
    assert!(err(&with("signature", "x".into())).contains("unknown field"));
    assert!(err(&with(
        "limits",
        serde_json::json!({"memory_mib": 64, "pids": 8, "cpu": 1})
    ))
    .contains("unknown field"));
}

#[test]
fn unknown_permission_is_refused() {
    assert!(parse(&with("permissions", serde_json::json!(["camera"]))).is_err());
    assert!(parse(&with(
        "permissions",
        serde_json::json!(["network", "network"])
    ))
    .is_err());
    assert!(parse(&with(
        "permissions",
        serde_json::json!(["storage.shared.media:ro", "storage.shared.media:rw"])
    ))
    .is_err());
}

#[test]
fn another_schema_version_says_so() {
    let b = with("schemaVersion", 3.into());
    assert_eq!(parse(&b), Err(Error::SchemaVersion(3)));
    // Even with keys this version doesn't know.
    let mut v: serde_json::Value = serde_json::from_slice(&b).unwrap();
    v["future"] = true.into();
    assert_eq!(
        parse(&serde_json::to_vec(&v).unwrap()),
        Err(Error::SchemaVersion(3))
    );
}

#[test]
fn too_large_is_refused_before_parsing() {
    let big = vec![b' '; MAX_BYTES + 1];
    assert_eq!(parse(&big), Err(Error::TooLarge(MAX_BYTES + 1)));
}

#[test]
fn ids() {
    for ok in [
        "com.example.player",
        "matte.files",
        "dev.dimmarr.jellyfin",
        "a.b-c.d1",
    ] {
        assert!(valid_id(ok), "{ok}");
    }
    for bad in [
        "",
        "player",
        "Com.example",
        "com..example",
        "com.-x",
        "com.x/y",
        ".a.b",
        "a.b.",
    ] {
        assert!(!valid_id(bad), "{bad}");
    }
}

#[test]
fn versions() {
    assert_eq!(parse_version("0.10.3"), Some((0, 10, 3)));
    for bad in ["1.2", "1.2.3.4", "01.2.3", "1.2.x", "", "1..2", "-1.2.3"] {
        assert_eq!(parse_version(bad), None, "{bad}");
    }
}

#[test]
fn entrypoint_must_be_absolute_and_inside() {
    for bad in [
        serde_json::json!([]),
        serde_json::json!(["bin/player"]),
        serde_json::json!(["/app/../etc/x"]),
        serde_json::json!(["/"]),
        serde_json::json!(["/app//x"]),
    ] {
        assert!(parse(&with("entrypoint", bad.clone())).is_err(), "{bad}");
    }
}

#[test]
fn env_cannot_touch_what_the_system_sets() {
    for name in ["LD_PRELOAD", "PATH", "MATTE_APP_ID", "lower", "1X", "HOME"] {
        let b = with("env", serde_json::json!({ name: "x" }));
        assert!(parse(&b).is_err(), "{name}");
    }
}

#[test]
fn min_api_must_be_served() {
    assert!(parse(&with("min_api", serde_json::json!({"ui": 2}))).is_err());
    assert!(parse(&with("min_api", serde_json::json!({"media": 1}))).is_err());
    assert!(parse(&with("min_api", serde_json::json!({"ui": 0}))).is_err());
}

#[test]
fn limits_are_bounded() {
    assert!(parse(&with(
        "limits",
        serde_json::json!({"memory_mib": 8, "pids": 64})
    ))
    .is_err());
    assert!(parse(&with(
        "limits",
        serde_json::json!({"memory_mib": 64, "pids": 100000})
    ))
    .is_err());
}

#[test]
fn tile_fields() {
    assert!(parse(&with("color", "#6A4BC4".into())).is_ok());
    assert!(parse(&with("color", "red".into())).is_err());
    // The banner is a layer of the artifact, not a key (decision 0035).
    assert!(parse(&with("banner", "share/banner.png".into())).is_err());
    assert!(parse(&with("icon", "icon.png".into())).is_err());
    assert!(parse(&with("mono", "Abc".into())).is_err());
}

#[test]
fn installing_apps_is_a_socket_of_appd() {
    let m = parse(&with("permissions", serde_json::json!(["apps.install"]))).unwrap();
    assert_eq!(m.apis(), vec![Api::Ui, Api::Lifecycle, Api::Apps]);
    assert!(!Api::Apps.shells());
}

#[test]
fn network_permission_adds_no_socket() {
    let m = parse(&with("permissions", serde_json::json!(["network"]))).unwrap();
    assert!(m.network());
    assert_eq!(m.apis(), vec![Api::Ui, Api::Lifecycle]);
}

#[test]
fn audio_comes_with_min_api() {
    let m = parse(&with(
        "min_api",
        serde_json::json!({ "ui": 1, "lifecycle": 1, "audio": 1 }),
    ))
    .unwrap();
    assert_eq!(
        m.apis(),
        vec![Api::Ui, Api::Lifecycle, Api::Storage, Api::Audio]
    );
    assert!(Api::Audio.shells());
    assert!(parse(&with("min_api", serde_json::json!({ "audio": 2 }))).is_err());
}

#[test]
fn wakelock_comes_with_min_api() {
    let m = parse(&with(
        "min_api",
        serde_json::json!({ "ui": 1, "lifecycle": 1, "wakelock": 1 }),
    ))
    .unwrap();
    assert!(m.apis().contains(&Api::Wakelock));
    assert!(Api::Wakelock.shells());
}

#[test]
fn json_schema_lists_every_served_api() {
    let schema: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../docs/apps/oci-manifest.schema.json"
    ))
    .unwrap();
    let apis = schema["properties"]["min_api"]["properties"]
        .as_object()
        .unwrap();
    assert_eq!(apis.len(), SERVED_APIS.len());
    for (name, version) in SERVED_APIS {
        assert_eq!(apis[*name]["maximum"], *version, "{name}");
    }
}

#[test]
fn json_schema_is_valid_json_and_names_every_key() {
    let schema: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../docs/apps/oci-manifest.schema.json"
    ))
    .unwrap();
    let props = schema["properties"].as_object().unwrap();
    let m = parse(PLAN_EXAMPLE.as_bytes()).unwrap();
    let mut full = serde_json::to_value(&m).unwrap();
    for k in ["color", "mono", "intents", "handles", "translations"] {
        full[k] = serde_json::Value::Null;
    }
    for k in full.as_object().unwrap().keys() {
        assert!(props.contains_key(k), "schema lacks {k}");
    }
    assert_eq!(props.len(), full.as_object().unwrap().len());
    let perms: Vec<&str> = schema["properties"]["permissions"]["items"]["enum"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    for p in perms {
        let v: Permission = serde_json::from_value(p.into()).unwrap();
        assert_eq!(serde_json::to_value(v).unwrap(), p);
    }
}

#[test]
fn permission_names_are_the_manifests() {
    for p in [
        Permission::Ui,
        Permission::Lifecycle,
        Permission::SharedMediaRead,
        Permission::SharedMediaWrite,
        Permission::Network,
        Permission::InstallApps,
    ] {
        assert_eq!(serde_json::to_value(p).unwrap(), p.name());
    }
    assert!(Permission::Ui.implicit() && !Permission::Network.implicit());
}

#[test]
fn names_come_in_other_languages() {
    let m = parse(&with("translations", serde_json::json!({ "fr": { "name": "Lecteur" } }))).unwrap();
    let names = m.names();
    assert_eq!(names[""], m.name);
    assert_eq!(names["fr"], "Lecteur");
    for bad in [
        serde_json::json!({ "français": { "name": "Lecteur" } }),
        serde_json::json!({ "fr": { "name": "" } }),
        serde_json::json!({ "fr": { "name": "x", "summary": "y" } }),
    ] {
        assert!(parse(&with("translations", bad)).is_err());
    }
}

/// The example in schema version 2, with `extra`'s keys.
fn v2(extra: serde_json::Value) -> Vec<u8> {
    let mut v: serde_json::Value = serde_json::from_str(PLAN_EXAMPLE).unwrap();
    v["schemaVersion"] = 2.into();
    for (k, x) in extra.as_object().unwrap() {
        v[k] = x.clone();
    }
    serde_json::to_vec(&v).unwrap()
}

#[test]
fn version_1_has_an_icon_and_its_handles_are_uri_patterns() {
    let m = parse(&with("handles", serde_json::json!(["tmdb"]))).unwrap();
    assert!(m.has_launcher());
    assert_eq!(m.uri_patterns().collect::<Vec<_>>(), ["tmdb"]);
    let uri = serde_json::json!([{ "type": "uri", "patterns": ["tmdb"] }]);
    assert!(err(&with("intents", uri)).contains("schemaVersion"));
}

#[test]
fn version_2_declares_its_icon_and_intents() {
    let m = parse(&v2(serde_json::json!({}))).unwrap();
    assert!(!m.has_launcher(), "no icon unless it accepts launch");
    assert_eq!(m.uri_patterns().count(), 0);
    let m = parse(&v2(serde_json::json!({
        "min_api": { "ui": 1, "lifecycle": 1 },
        "intents": [
            { "type": "launch" },
            { "type": "uri", "patterns": ["tmdb", "https://example.com/watch"] },
        ],
    })))
    .unwrap();
    assert!(m.has_launcher());
    assert_eq!(
        m.uri_patterns().collect::<Vec<_>>(),
        ["tmdb", "https://example.com/watch"]
    );
    assert_eq!(parse(m.to_json().as_bytes()).unwrap(), m, "round trip");
}

#[test]
fn bad_intents_are_refused() {
    for bad in [
        serde_json::json!({ "handles": ["tmdb"] }),
        serde_json::json!({ "launcher": true }),
        serde_json::json!({ "intents": [{ "type": "launch" }, { "type": "launch" }] }),
        serde_json::json!({ "intents": [{ "type": "launch", "patterns": ["a"] }] }),
        serde_json::json!({ "intents": [{ "type": "share" }] }),
        serde_json::json!({ "intents": [{ "type": "uri" }] }),
        serde_json::json!({ "intents": [{ "type": "uri", "patterns": [] }] }),
        serde_json::json!({ "intents": [{ "type": "uri", "patterns": [""] }] }),
        serde_json::json!({ "intents": [{ "type": "uri", "patterns": ["a"], "x": 1 }] }),
        serde_json::json!({ "intents": [
            { "type": "uri", "patterns": ["a"] }, { "type": "uri", "patterns": ["b"] }
        ] }),
        serde_json::json!({ "schemaVersion": 3 }),
    ] {
        assert!(parse(&v2(bad.clone())).is_err(), "{bad}");
    }
}

#[test]
fn an_icon_always_and_a_banner_with_launch() {
    let hidden = parse(&v2(serde_json::json!({}))).unwrap();
    assert!(hidden.check_pictures(true, false).is_ok());
    assert!(hidden.check_pictures(false, true).unwrap_err().contains("icon"));
    let launch = serde_json::json!({ "intents": [{ "type": "launch" }] });
    let shown = parse(&v2(launch)).unwrap();
    assert!(shown.check_pictures(true, true).is_ok());
    assert!(shown.check_pictures(true, false).unwrap_err().contains("banner"));
    assert!(shown.check_pictures(false, true).is_err());
    // Version 1 had neither to give.
    let old = parse(PLAN_EXAMPLE.as_bytes()).unwrap();
    assert!(old.check_pictures(false, false).is_ok());
}

#[test]
fn an_icon_is_a_square_png() {
    let png = |w: u32, h: u32| {
        let mut b = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        b.extend(w.to_be_bytes());
        b.extend(h.to_be_bytes());
        b
    };
    assert!(check_icon(&png(512, 512)).is_ok());
    assert!(check_icon(&png(1280, 720)).unwrap_err().contains("1280x720"));
    assert!(check_icon(&png(0, 0)).is_err());
    assert!(check_icon(b"GIF89a").is_err());
    assert!(check_icon(&png(512, 512)[..20]).is_err(), "cut short");
    assert!(check_banner(&png(1280, 720)).is_ok());
    assert!(check_banner(b"GIF89a").is_err());
}
