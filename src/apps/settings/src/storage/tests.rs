use super::*;
use slint::Model;

#[test]
fn mountinfo_decodes_paths_and_device_numbers() {
    let mounts = parse_mountinfo(
        "24 1 8:17 / /run/media/My\\040Drive rw,nosuid - exfat /dev/sdb1 rw\n25 1 8:2 / /data ro,relatime - ext4 /dev/sda2 ro",
    );
    assert_eq!(mounts.len(), 2);
    assert_eq!(mounts[0].mountpoint, "/run/media/My Drive");
    assert_eq!(mounts[0].devno, "8:17");
    assert_eq!(mounts[1].mountpoint, "/data");
}

#[test]
fn capacity_formatting_uses_decimal_units_and_keeps_bytes_readable() {
    assert_eq!(format_size(752), "752 B");
    assert_eq!(format_size(1_500_000_000), "1.5 GB");
    assert_eq!(format_size(2_000_000_000_000), "2.0 TB");
}

#[test]
fn partition_order_compares_partition_numbers_naturally() {
    assert_eq!(
        natural_device_order("nvme0n1p2", "nvme0n1p10"),
        std::cmp::Ordering::Less
    );
}

fn part(name: &str, mountpoint: Option<&str>, total: u64, free: Option<u64>) -> Partition {
    Partition {
        name: name.into(),
        mountpoint: mountpoint.map(Into::into),
        total_bytes: total,
        used_bytes: free.map(|free| total - free),
        free_bytes: free,
    }
}

fn internal(partitions: Vec<Partition>) -> Disk {
    Disk {
        name: "vda".into(),
        model: "Example".into(),
        removable: false,
        partitions,
    }
}

fn app(id: &str, name: &str) -> matte_app::AppInfo {
    matte_app::AppInfo {
        id: id.into(),
        name: name.into(),
        version: "1.0".into(),
        source: matte_app::AppSource::Sandboxed,
        dir: String::new(),
        icon: None,
        launcher: true,
        uris: vec![],
        default_for: vec![],
        running: false,
        channels: 0,
        live_tv: false,
        live_channels: 0,
        error: None,
    }
}

#[test]
fn summary_counts_free_space_outside_the_system() {
    let inventory = Inventory {
        disks: vec![internal(vec![
            part("vda1", Some("/"), 100, Some(60)),
            part("vda2", Some("/data"), 800, Some(500)),
            part("vda3", None, 100, None),
        ])],
    };
    let summary = internal_summary(&inventory, &[], None);
    assert_eq!(
        summary,
        Summary {
            total: 1000,
            free: 500,
            apps: None
        }
    );
    let card = summary_data(&summary);
    assert_eq!(card.title.as_str(), "500 B free of 1.0 KB");
    let segments: Vec<_> = card.segments.iter().collect();
    assert_eq!(segments.len(), 2);
    assert_eq!(segments[0].label.as_str(), "Used");
    assert_eq!(segments[0].amount.as_str(), "500 B");
    assert_eq!(segments[1].label.as_str(), "Free");
    assert_eq!(segments[1].offset, 0.5);
}

#[test]
fn summary_splits_used_into_system_and_apps() {
    let summary = Summary {
        total: 1000,
        free: 400,
        apps: Some(150),
    };
    let segments: Vec<_> = summary_data(&summary).segments.iter().collect();
    let labels: Vec<_> = segments.iter().map(|s| s.label.to_string()).collect();
    assert_eq!(labels, ["System", "Apps", "Free"]);
    assert_eq!(segments[0].amount.as_str(), "450 B");
    assert_eq!(segments[1].category, 1);
    assert_eq!(segments[1].fraction, 0.15);
    // Apps can't take more than what's used.
    let full = Summary {
        apps: Some(5000),
        ..summary
    };
    let segments: Vec<_> = summary_data(&full).segments.iter().collect();
    assert_eq!(segments[0].amount.as_str(), "0 B");
    assert_eq!(segments[1].amount.as_str(), "600 B");
}

#[test]
fn external_drive_shows_free_of_size() {
    let usb = Disk {
        name: "sdb".into(),
        model: "SanDisk Extreme".into(),
        removable: true,
        partitions: vec![part(
            "sdb1",
            Some("/run/media/usb"),
            2_000_000_000,
            Some(1_500_000_000),
        )],
    };
    let empty = Disk {
        name: "sdc".into(),
        model: String::new(),
        removable: true,
        partitions: vec![part("sdc1", None, 8_000_000_000, None)],
    };
    let inventory = Inventory {
        disks: vec![internal(vec![]), usb, empty],
    };
    assert_eq!(
        external_drives(&inventory, &[]),
        [
            (
                "SanDisk Extreme".to_string(),
                "1.5 GB free of 2.0 GB".to_string()
            ),
            ("USB drive 2".to_string(), "8.0 GB".to_string()),
        ]
    );
    // The USB drives aren't internal storage.
    assert_eq!(internal_summary(&inventory, &[], None).total, 0);
}

#[test]
fn apps_stay_alphabetical_until_all_are_measured() {
    let mut broken = app("c", "Broken");
    broken.error = Some("bad manifest".into());
    let apps = [app("z", "zebra"), app("a", "Alpha"), broken];
    let names: Vec<_> = app_order(&apps, None)
        .iter()
        .map(|a| a.name.as_str())
        .collect();
    assert_eq!(names, ["Alpha", "zebra"]);
}

#[test]
fn apps_sort_largest_first() {
    let apps = [app("a", "Alpha"), app("b", "Beta"), app("c", "Gamma")];
    let sizes = HashMap::from([
        ("a".to_string(), 10),
        ("b".to_string(), 30),
        ("c".to_string(), 10),
    ]);
    let names: Vec<_> = app_order(&apps, Some(&sizes))
        .iter()
        .map(|a| a.name.as_str())
        .collect();
    assert_eq!(names, ["Beta", "Alpha", "Gamma"]);
}
#[test]
fn scan_groups_a_mounted_partition_under_its_parent_disk() {
    use std::os::unix::fs::symlink;

    let root = std::env::temp_dir().join(format!("matte-storage-scan-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let devices = root.join("devices/nvme0n1");
    let partition = devices.join("nvme0n1p1");
    let class = root.join("sys/class/block");
    let devnos = root.join("sys/dev/block");
    let mounted = root.join("mounts/data");
    for dir in [
        devices.join("device"),
        partition.clone(),
        class.clone(),
        devnos.clone(),
        mounted.clone(),
    ] {
        std::fs::create_dir_all(dir).unwrap();
    }
    std::fs::write(devices.join("size"), "100\n").unwrap();
    std::fs::write(devices.join("removable"), "0\n").unwrap();
    std::fs::write(devices.join("device/model"), "Example NVMe\n").unwrap();
    std::fs::write(partition.join("size"), "80\n").unwrap();
    std::fs::write(partition.join("partition"), "1\n").unwrap();
    symlink(&devices, class.join("nvme0n1")).unwrap();
    symlink(&partition, class.join("nvme0n1p1")).unwrap();
    symlink(&partition, devnos.join("259:1")).unwrap();
    std::fs::write(
        root.join("mountinfo"),
        format!(
            "24 1 259:1 / {} rw,relatime - ext4 /dev/nvme0n1p1 rw\n",
            mounted.display()
        ),
    )
    .unwrap();

    let inventory = scan_at(&class, &devnos, &root.join("mountinfo"));
    assert_eq!(inventory.disks.len(), 1);
    let disk = &inventory.disks[0];
    assert_eq!(disk.name, "nvme0n1");
    assert_eq!(disk.model, "Example NVMe");
    assert_eq!(disk.partitions.len(), 1);
    let partition = &disk.partitions[0];
    assert_eq!(partition.name, "nvme0n1p1");
    assert_eq!(
        partition.mountpoint.as_deref(),
        Some(mounted.to_str().unwrap())
    );
    assert!(partition.used_bytes.is_some());
    assert!(partition.free_bytes.is_some());

    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn empty_slots_optical_drives_and_emmc_boot_areas_are_not_storage() {
    use std::os::unix::fs::symlink;

    let root = std::env::temp_dir().join(format!("matte-storage-skip-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let class = root.join("sys/class/block");
    let devnos = root.join("sys/dev/block");
    std::fs::create_dir_all(&class).unwrap();
    std::fs::create_dir_all(&devnos).unwrap();
    // name, sectors, removable
    for (name, size, removable) in [
        ("sda", "1000", "0"),
        ("sdb", "0", "1"),
        ("sr0", "2000", "1"),
        ("mmcblk0", "1000", "0"),
        ("mmcblk0boot0", "100", "0"),
        ("mmcblk0rpmb", "100", "0"),
    ] {
        let dir = root.join("devices").join(name);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("size"), size).unwrap();
        std::fs::write(dir.join("removable"), removable).unwrap();
        symlink(&dir, class.join(name)).unwrap();
    }
    std::fs::write(root.join("mountinfo"), "").unwrap();

    let inventory = scan_at(&class, &devnos, &root.join("mountinfo"));
    let names: Vec<_> = inventory.disks.iter().map(|d| d.name.as_str()).collect();
    assert_eq!(names, ["mmcblk0", "sda"]);

    let _ = std::fs::remove_dir_all(root);
}
