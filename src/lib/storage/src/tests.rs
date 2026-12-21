use super::*;

fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("matte-storage-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    d
}

#[test]
fn keys_become_file_names_and_back() {
    for key in [
        "token",
        "a.b-c_d",
        "pages/1?sort=name",
        ".hidden",
        "é 🎬",
        "100%",
    ] {
        let name = encode(key).unwrap();
        assert!(!is_partial(&name), "{name}");
        assert!(!name.contains('/'), "{name}");
        assert_eq!(decode(&name).as_deref(), Some(key));
    }
    assert_eq!(encode("pages/1").unwrap(), "pages%2F1");
    assert!(encode("").is_err());
    assert!(encode(&"x".repeat(241)).is_err());
    assert!(encode(&"x".repeat(240)).is_ok());
}

#[test]
fn local_storage_keeps_values_by_key() {
    let dir = temp("local");
    let s = LocalStorage::new(&dir);
    assert_eq!(s.get("token").unwrap(), None);
    assert!(s.keys().unwrap().is_empty(), "nothing made before a write");
    s.set("token", "abc").unwrap();
    s.set("server/url", b"https://nas:8096").unwrap();
    assert_eq!(s.get_string("token").unwrap().as_deref(), Some("abc"));
    s.set("token", "def").unwrap();
    assert_eq!(s.get("token").unwrap().as_deref(), Some(&b"def"[..]));
    // JSON.
    #[derive(serde::Serialize, serde::Deserialize, PartialEq, Debug)]
    struct Place {
        uri: String,
        position_ms: u64,
    }
    let p = Place {
        uri: "file:///a.mkv".into(),
        position_ms: 754_000,
    };
    s.set_json("place", &p).unwrap();
    assert_eq!(s.get_json::<Place>("place").unwrap(), Some(p));
    assert!(s.get_json::<Place>("token").is_err(), "not JSON");
    // Large values, without holding them.
    let big = vec![7u8; 300_000];
    assert_eq!(s.set_from("big", &mut &big[..]).unwrap(), 300_000);
    let mut back = Vec::new();
    s.open("big")
        .unwrap()
        .unwrap()
        .read_to_end(&mut back)
        .unwrap();
    assert_eq!(back, big);
    assert_eq!(s.keys().unwrap(), ["big", "place", "server/url", "token"]);
    assert_eq!(s.size().unwrap(), 300_000 + 3 + 16 + 44);
    assert_eq!(fs::read(s.path("token").unwrap().unwrap()).unwrap(), b"def");
    assert_eq!(s.path("nope").unwrap(), None);
    // Nothing half-written left behind.
    assert!(fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .all(|e| !is_partial(&e.file_name().to_string_lossy())));
    assert!(s.remove("token").unwrap());
    assert!(!s.remove("token").unwrap() && !s.contains("token"));
    // Another handle on the same folder sees the same.
    assert!(LocalStorage::new(&dir).contains("place"));
    s.clear().unwrap();
    assert!(s.keys().unwrap().is_empty());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_folder_is_measured_and_emptied() {
    let dir = temp("usage");
    let s = LocalStorage::new(local_dir(&dir));
    s.set("big", vec![1u8; 100_000]).unwrap();
    fs::create_dir_all(dir.join("own/deeper")).unwrap();
    fs::write(dir.join("own/deeper/file"), vec![2u8; 50_000]).unwrap();
    let used = dir_size(&dir);
    assert!(used >= 150_000, "{used}");
    assert_eq!(dir_size(&dir.join("nope")), 0);
    empty_dir(&dir).unwrap();
    assert!(dir.is_dir() && fs::read_dir(&dir).unwrap().count() == 0);
    assert!(dir_size(&dir) < 10_000);
    assert!(!s.contains("big"));
    empty_dir(&dir.join("nope")).unwrap();
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_failed_write_keeps_the_old_value() {
    let dir = temp("failed");
    let s = CacheStorage::new(&dir);
    s.set("page", "old").unwrap();
    struct Broken;
    impl Read for Broken {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::other("the server went away"))
        }
    }
    assert!(s.set_from("page", &mut Broken).is_err());
    assert_eq!(s.get_string("page").unwrap().as_deref(), Some("old"));
    assert_eq!(
        fs::read_dir(&dir).unwrap().count(),
        1,
        "the half-written file is gone"
    );
    let _ = fs::remove_dir_all(&dir);
}

fn aged(path: &Path, secs_ago: u64) {
    let f = File::options().write(true).open(path).unwrap();
    f.set_modified(SystemTime::now() - Duration::from_secs(secs_ago))
        .unwrap();
}

#[test]
fn caches_lose_the_least_recently_used_first() {
    let root = temp("trim");
    let a = CacheStorage::new(root.join("org.example.a"));
    let b = CacheStorage::new(root.join("org.example.b"));
    // Each 100 bytes; the older the number, the longer ago it was used.
    for (s, key, ago) in [
        (&a, "a1", 500),
        (&a, "a2", 400),
        (&b, "b1", 300),
        (&b, "b2", 200),
        (&a, "a3", 100),
    ] {
        s.set(key, [0u8; 100]).unwrap();
        aged(&s.dir().join(key), ago);
    }
    // Reading a1 makes it the most recently used.
    assert!(a.get("a1").unwrap().is_some());
    let none = Limits {
        min_free: 0,
        target_free: 0,
        per_app: 0,
    };
    assert_eq!(
        trim(&root, 1_000, &none),
        Trimmed::default(),
        "nothing to do"
    );
    // One app past its share (300 of 200): its least recently used
    // goes, a2, not a1 (older, but just read).
    let share = Limits {
        per_app: 200,
        ..none
    };
    assert_eq!(
        trim(&root, 1_000, &share),
        Trimmed {
            entries: 1,
            bytes: 100
        }
    );
    assert_eq!(a.keys().unwrap(), ["a1", "a3"]);
    assert_eq!(b.keys().unwrap(), ["b1", "b2"]);
    // The disk short (50 free, 200 wanted from under 100): everyone's,
    // oldest first, until there's enough: b1 then b2.
    let short = Limits {
        min_free: 100,
        target_free: 200,
        per_app: 0,
    };
    assert_eq!(
        trim(&root, 50, &short),
        Trimmed {
            entries: 2,
            bytes: 200
        }
    );
    assert!(b.keys().unwrap().is_empty());
    assert_eq!(a.keys().unwrap(), ["a1", "a3"]);
    // A write left half-done long ago goes; a recent one stays.
    let old = root.join("org.example.a/.write-1-0");
    let new = root.join("org.example.a/.write-1-1");
    fs::write(&old, "x").unwrap();
    fs::write(&new, "x").unwrap();
    aged(&old, 2 * 3600);
    assert_eq!(trim(&root, 1_000, &none).entries, 1);
    assert!(!old.exists() && new.exists());
    // No caches at all.
    assert_eq!(trim(&root.join("nope"), 0, &short), Trimmed::default());
    assert!(free_bytes(&std::env::temp_dir()).unwrap() > 0);
    let _ = fs::remove_dir_all(&root);
}
