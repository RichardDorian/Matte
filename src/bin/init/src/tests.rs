use super::*;

#[test]
fn ext4_features_missing_and_impossible() {
    let sb = |ro_compat: u32, inode_size: u16| {
        let mut b = [0u8; 1024];
        b[0x64..0x68].copy_from_slice(&ro_compat.to_le_bytes());
        b[0x58..0x5A].copy_from_slice(&inode_size.to_le_bytes());
        b
    };
    let want: Vec<String> = ["verity", "quota", "project"].map(String::from).into();
    // A data partition from before: all three to add.
    assert_eq!(missing_features(&sb(0, 256), &want), (want.clone(), vec![]));
    // Already there: nothing.
    assert_eq!(
        missing_features(&sb(0x8000 | 0x0100 | 0x2000, 256), &want).0,
        Vec::<String>::new()
    );
    // Small inodes: no project quota, the rest still.
    let (add, cannot) = missing_features(&sb(0x8000, 128), &want);
    assert_eq!(add, vec!["quota".to_string()]);
    assert!(
        cannot[0].starts_with("project: needs 256-byte inodes"),
        "{cannot:?}"
    );
    assert!(!missing_features(&sb(0, 256), &["casefold".into()])
        .1
        .is_empty());
}

#[test]
fn data_partition_only_from_the_boot_disk() {
    // Booted from a USB stick (sda2): the PC's nvme0n1p3 "data" is off limits.
    assert!(label_allowed(Some("sda"), Some("sda")));
    assert!(!label_allowed(Some("nvme0n1"), Some("sda")));
    // QEMU: root is the whole vda, data is vdb.
    assert!(label_allowed(Some("vdb"), None));
}

#[test]
fn shipped_config_parses() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../external/board/common/rootfs-overlay/etc/matte/services.toml");
    let text = std::fs::read_to_string(&path).unwrap();
    let cfg: Config = toml::from_str(&text).unwrap();
    assert_eq!(cfg.service[0].name, "shell", "the shell must start first");
    assert!(cfg.service.iter().all(|s| !s.exec.is_empty()));
    let pos = |n: &str| cfg.service.iter().position(|s| s.name == n).unwrap();
    assert!(
        pos("dbus") < pos("iwd") && pos("iwd") < pos("netd"),
        "dbus, then iwd, then netd"
    );
    assert!(cfg.dir.iter().any(|d| d.path == "/run/dbus"));
    // Decision 0054: data grows on first boot; efivarfs where there is
    // UEFI, quietly skipped elsewhere.
    let data = cfg.mount.iter().find(|m| m.target == "/data").unwrap();
    assert!(data.grow);
    let efi = cfg.mount.iter().find(|m| m.fstype == "efivarfs").unwrap();
    assert!(efi.optional);
    assert!(pos("updated") > pos("netd"));
    assert!(cfg.dir.iter().any(|d| d.path == "/data/update"));
}

#[test]
fn ext4_geometry_reads_32_and_64_bit_counts() {
    let mut sb = [0u8; 1024];
    assert_eq!(grow::ext4_geometry(&sb), None);
    sb[0x38..0x3A].copy_from_slice(&0xEF53u16.to_le_bytes());
    sb[0x18..0x1C].copy_from_slice(&2u32.to_le_bytes()); // 4096
    sb[0x04..0x08].copy_from_slice(&65536u32.to_le_bytes());
    assert_eq!(grow::ext4_geometry(&sb), Some((4096, 65536)));
    sb[0x150..0x154].copy_from_slice(&1u32.to_le_bytes());
    assert_eq!(grow::ext4_geometry(&sb), Some((4096, 65536)));
    sb[0x60..0x64].copy_from_slice(&0x80u32.to_le_bytes());
    assert_eq!(grow::ext4_geometry(&sb), Some((4096, (1 << 32) + 65536)));
}

fn temp_dir(what: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("matte-init-{what}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn spec(name: &str, ready: bool, after_ready: bool) -> ServiceSpec {
    ServiceSpec {
        name: name.into(),
        exec: vec!["/bin/true".into()],
        env: HashMap::new(),
        ready_socket: ready.then(|| name.into()),
        ready_path: None,
        after_ready,
    }
}

#[test]
fn boot_waits_only_where_asked() {
    // shell (ready), dbus (ready, starts at once), iwd, netd.
    let specs = [
        spec("shell", true, true),
        spec("dbus", true, false),
        spec("iwd", false, true),
        spec("netd", false, true),
    ];
    assert_eq!(boot_plan(&specs), vec![vec![], vec![], vec![0, 1], vec![]]);
    // Default: each waits for the one before it, if that one has a ready_*.
    let specs = [
        spec("shell", true, true),
        spec("a", false, true),
        spec("b", true, true),
        spec("c", false, true),
    ];
    assert_eq!(boot_plan(&specs), vec![vec![], vec![0], vec![], vec![2]]);
}

#[test]
fn shipped_config_starts_the_shell_alone() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../external/board/common/rootfs-overlay/etc/matte/services.toml");
    let cfg: Config = toml::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let plan = boot_plan(&cfg.service);
    let pos = |n: &str| cfg.service.iter().position(|s| s.name == n).unwrap();
    // Everything but dbus waits for the shell's socket, so the splash
    // has the machine to itself; iwd also waits for D-Bus.
    assert!(
        plan[pos("iwd")].contains(&pos("shell")) && plan[pos("iwd")].contains(&pos("dbus"))
    );
    for (i, s) in cfg.service.iter().enumerate().skip(1) {
        assert!(
            s.name == "dbus" || plan[..=i].iter().flatten().any(|&j| j == pos("shell")),
            "{}",
            s.name
        );
    }
}

#[test]
fn shutdown_remounts_every_mount_last_first() {
    let m = |t: &str| MountSpec {
        source: "x".into(),
        target: t.into(),
        fstype: "ext4".into(),
        options: String::new(),
        fallback_tmpfs: false,
        ext4_features: vec![],
        grow: false,
        optional: false,
    };
    assert_eq!(
        remount_order(&[m("/data"), m("/data/media"), m("/var")]),
        vec!["/var", "/data/media", "/data"]
    );
}

#[test]
fn ready_wait_ends_on_the_socket_or_the_death() {
    let dir = temp_dir("ready");
    let sock = dir.join("svc.sock");
    // Appears after 100 ms: found through inotify, long before the timeout.
    let s = sock.clone();
    let t = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        std::os::unix::net::UnixListener::bind(&s).unwrap()
    });
    let start = Instant::now();
    assert_eq!(
        wait_ready(&sock, true, Duration::from_secs(5), || true),
        Readiness::Ready
    );
    assert!(start.elapsed() < Duration::from_secs(1));
    drop(t.join());
    // A path that never comes, from a service that died: no 5 s wait.
    let start = Instant::now();
    assert_eq!(
        wait_ready(&dir.join("never"), false, Duration::from_secs(5), || false),
        Readiness::Exited
    );
    assert!(start.elapsed() < Duration::from_millis(500));
    assert_eq!(
        wait_ready(
            &dir.join("never"),
            false,
            Duration::from_millis(100),
            || true
        ),
        Readiness::TimedOut
    );
    // Without inotify (no such directory): polled.
    assert_eq!(
        wait_ready(
            &dir.join("no/dir"),
            false,
            Duration::from_millis(60),
            || true
        ),
        Readiness::TimedOut
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[allow(clippy::zombie_processes)] // reaped with waitpid, like init does
fn exit_is_seen_without_reaping() {
    let child = Command::new("/bin/sh")
        .args(["-c", "exit 3"])
        .spawn()
        .unwrap();
    let pid = child.id();
    let start = Instant::now();
    while !has_exited(pid) {
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(5));
    }
    // Still there to be reaped, with its status.
    let mut status = 0;
    assert_eq!(
        unsafe { libc::waitpid(pid as i32, &mut status, 0) },
        pid as i32
    );
    assert_eq!(libc::WEXITSTATUS(status), 3);
}

#[test]
fn stdout_and_stderr_share_one_log_and_one_rotation() {
    let dir = temp_dir("pump");
    let console = Arc::new(Console::silent());
    let mut svc = Service {
        spec: ServiceSpec {
            exec: vec![
                "/bin/sh".into(),
                "-c".into(),
                // Over LOG_MAX_BYTES on both streams, then one last line each.
                "i=0; while [ $i -lt 1200 ]; do echo \"out $i $(printf %0900d 0)\"; echo \"err $i\" >&2; i=$((i+1)); done; \
                 echo last-out; echo last-err >&2"
                    .into(),
            ],
            ..spec("svc", false, true)
        },
        pid: None,
        restarts: 0,
        recent_failures: vec![],
        restart_at: None,
        stopping: false,
        kill_at: None,
    };
    spawn(&mut svc, &dir, &console);
    let pid = svc.pid.unwrap() as i32;
    assert_eq!(unsafe { libc::waitpid(pid, std::ptr::null_mut(), 0) }, pid);
    // The pump ends at the end of the pipe; give it a moment.
    let log = dir.join("svc.log");
    let start = Instant::now();
    while !std::fs::read_to_string(&log)
        .unwrap_or_default()
        .contains("last-err")
    {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "pump never finished"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    std::thread::sleep(Duration::from_millis(50));
    let current = std::fs::read_to_string(&log).unwrap();
    let old = std::fs::read_to_string(dir.join("svc.log.1")).unwrap();
    // Rotated once; nothing went to the renamed file after that.
    assert!(old.len() as u64 >= LOG_MAX_BYTES && old.len() as u64 <= LOG_MAX_BYTES + 1000);
    assert!(
        current.ends_with("last-err\n") || current.ends_with("last-out\n"),
        "{}",
        &current[current.len() - 40..]
    );
    let lines = old.lines().count() + current.lines().count();
    assert_eq!(lines, 2 * 1200 + 2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn board_services_are_appended() {
    // The QEMU board's services.d adds the Wi-Fi test access point.
    let dir = std::env::temp_dir().join(format!("matte-init-cfg-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("services.d")).unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../external/board");
    std::fs::copy(
        root.join("common/rootfs-overlay/etc/matte/services.toml"),
        dir.join("services.toml"),
    )
    .unwrap();
    std::fs::copy(
        root.join("qemu/rootfs-overlay/etc/matte/services.d/wifi-testbed.toml"),
        dir.join("services.d/wifi-testbed.toml"),
    )
    .unwrap();
    let cfg = load_config(dir.join("services.toml").to_str().unwrap()).unwrap();
    assert_eq!(cfg.service.last().unwrap().name, "wifi-testbed");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn development_services_parse() {
    // The serial shell and the debug bridge (decision 0065).
    let dir = std::env::temp_dir().join(format!("matte-init-dev-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("services.d")).unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../external/board/common");
    std::fs::copy(
        root.join("rootfs-overlay/etc/matte/services.toml"),
        dir.join("services.toml"),
    )
    .unwrap();
    let dev = root.join("dev/rootfs-overlay/etc/matte/services.d");
    for e in std::fs::read_dir(&dev).unwrap().flatten() {
        std::fs::copy(e.path(), dir.join("services.d").join(e.file_name())).unwrap();
    }
    let cfg = load_config(dir.join("services.toml").to_str().unwrap()).unwrap();
    let names: Vec<&str> = cfg.service.iter().map(|s| s.name.as_str()).collect();
    assert!(names.contains(&"serial-shell") && names.contains(&"bridged"), "{names:?}");
    // iwd with debug output replaces iwd, in its place (before netd).
    assert_eq!(names.iter().filter(|n| **n == "iwd").count(), 1, "{names:?}");
    let iwd = names.iter().position(|n| *n == "iwd").unwrap();
    assert!(iwd < names.iter().position(|n| *n == "netd").unwrap());
    assert_eq!(cfg.service[iwd].exec, ["/usr/libexec/iwd", "-d"]);
    assert!(cfg.dir.iter().any(|d| d.path == "/data/bridge"));
    let _ = std::fs::remove_dir_all(&dir);
}
