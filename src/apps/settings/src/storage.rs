//! Read-only map of physical disks, their partitions and mounted filesystems.

use super::*;
use std::collections::{BTreeMap, HashMap};
use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Inventory {
    pub disks: Vec<Disk>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Disk {
    pub name: String,
    pub model: String,
    pub removable: bool,
    pub partitions: Vec<Partition>,
}

/// A partition (or a disk with a filesystem on all of it), its size, and
/// its use when mounted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Partition {
    pub name: String,
    pub mountpoint: Option<String>,
    /// Its size on the drive, known whether it is mounted or not.
    pub total_bytes: u64,
    pub used_bytes: Option<u64>,
    pub free_bytes: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Mount {
    devno: String,
    mountpoint: String,
}

#[derive(Debug)]
struct BlockNode {
    name: String,
    parent: String,
    is_partition: bool,
    path: PathBuf,
}

/// The drives as the kernel sees them. `MATTE_STORAGE_ROOT` stands in for
/// the system's (`sys/class/block`, `sys/dev/block` and `mountinfo` in
/// it), for tests.
pub fn scan() -> Inventory {
    if let Some(root) = std::env::var_os("MATTE_STORAGE_ROOT") {
        let root = Path::new(&root);
        return scan_at(
            &root.join("sys/class/block"),
            &root.join("sys/dev/block"),
            &root.join("mountinfo"),
        );
    }
    scan_at(
        Path::new("/sys/class/block"),
        Path::new("/sys/dev/block"),
        Path::new("/proc/self/mountinfo"),
    )
}

fn scan_at(class_block: &Path, dev_block: &Path, mountinfo: &Path) -> Inventory {
    let mounts = std::fs::read_to_string(mountinfo)
        .map(|s| parse_mountinfo(&s))
        .unwrap_or_default();
    let mut by_device: HashMap<String, Vec<Mount>> = HashMap::new();
    for mount in mounts {
        if let Some(name) = block_name(dev_block, &mount.devno) {
            by_device.entry(name).or_default().push(mount);
        }
    }

    let Ok(entries) = std::fs::read_dir(class_block) else {
        return Inventory::default();
    };
    let mut nodes = BTreeMap::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Ok(path) = std::fs::canonicalize(entry.path()) else {
            continue;
        };
        // Nothing in it (an empty card reader slot, a drive without a
        // disc): not storage to show.
        if virtual_block(&name, &path) || read_number(&entry.path().join("size")) == 0 {
            continue;
        }
        let is_partition = entry.path().join("partition").exists();
        let parent = if is_partition {
            path.parent()
                .and_then(Path::file_name)
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| name.clone())
        } else {
            name.clone()
        };
        nodes.insert(
            name.clone(),
            BlockNode {
                name,
                parent,
                is_partition,
                path,
            },
        );
    }

    let mut disks = Vec::new();
    for node in nodes.values().filter(|n| !n.is_partition) {
        let mut partitions = nodes
            .values()
            .filter(|p| p.is_partition && p.parent == node.name)
            .map(|part| partition(part, &by_device))
            .collect::<Vec<_>>();
        if partitions.is_empty() {
            // Some filesystems (notably removable media) occupy the whole disk.
            partitions.push(partition(node, &by_device));
        }
        partitions.sort_by(|a, b| natural_device_order(&a.name, &b.name));
        disks.push(Disk {
            name: node.name.clone(),
            model: disk_model(node),
            removable: read_number(&node.path.join("removable")) != 0
                || node.path.ancestors().any(|parent| {
                    std::fs::read_link(parent.join("subsystem"))
                        .is_ok_and(|subsystem| subsystem.ends_with("usb"))
                }),
            partitions,
        });
    }
    disks.sort_by(|a, b| natural_device_order(&a.name, &b.name));
    Inventory { disks }
}

fn partition(node: &BlockNode, by_device: &HashMap<String, Vec<Mount>>) -> Partition {
    // `size` counts 512-byte sectors, whatever the drive's own sector size.
    let total_bytes = read_number(&node.path.join("size")).saturating_mul(512);
    let Some(mount) = by_device.get(&node.name).and_then(|v| preferred_mount(v)) else {
        return Partition {
            name: node.name.clone(),
            mountpoint: None,
            total_bytes,
            used_bytes: None,
            free_bytes: None,
        };
    };
    let (used_bytes, free_bytes) = filesystem_usage(Path::new(&mount.mountpoint)).unzip();
    Partition {
        name: node.name.clone(),
        mountpoint: Some(mount.mountpoint.clone()),
        total_bytes,
        used_bytes,
        free_bytes,
    }
}

fn preferred_mount(mounts: &[Mount]) -> Option<&Mount> {
    mounts
        .iter()
        .find(|m| m.mountpoint == "/data")
        .or_else(|| mounts.iter().find(|m| m.mountpoint == "/"))
        .or_else(|| {
            mounts
                .iter()
                .find(|m| m.mountpoint.starts_with("/run/media/"))
        })
        .or_else(|| mounts.first())
}

fn parse_mountinfo(text: &str) -> Vec<Mount> {
    text.lines()
        .filter_map(|line| {
            let (left, _) = line.split_once(" - ")?;
            let fields: Vec<_> = left.split_whitespace().collect();
            Some(Mount {
                devno: fields.get(2)?.to_string(),
                mountpoint: unescape_mount(fields.get(4)?),
            })
        })
        .collect()
}

fn unescape_mount(s: &str) -> String {
    s.replace("\\040", " ")
        .replace("\\011", "\t")
        .replace("\\012", "\n")
        .replace("\\134", "\\")
}

fn block_name(dev_block: &Path, devno: &str) -> Option<String> {
    std::fs::canonicalize(dev_block.join(devno))
        .ok()?
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
}

/// Block devices that aren't a drive's storage: virtual ones, optical
/// drives (the Discs app's), and an eMMC's boot and RPMB areas.
fn virtual_block(name: &str, path: &Path) -> bool {
    name.starts_with("loop")
        || name.starts_with("sr")
        || (name.starts_with("mmcblk") && (name.contains("boot") || name.contains("rpmb")))
        || name.starts_with("ram")
        || name.starts_with("zram")
        || name.starts_with("dm-")
        || (name.starts_with("md")
            && name.len() > 2
            && name[2..].bytes().all(|byte| byte.is_ascii_digit()))
        || path.components().any(|c| c.as_os_str() == "virtual")
}

fn read_number(path: &Path) -> u64 {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0)
}

fn disk_model(node: &BlockNode) -> String {
    let device = node.path.join("device");
    let model = std::fs::read_to_string(device.join("model"))
        .or_else(|_| std::fs::read_to_string(device.join("name")))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let vendor = std::fs::read_to_string(device.join("vendor"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    match (vendor, model) {
        (Some(v), Some(m)) => format!("{v} {m}"),
        (_, Some(m)) => m,
        _ => String::new(),
    }
}

/// A mounted filesystem's used and available bytes.
fn filesystem_usage(path: &Path) -> Option<(u64, u64)> {
    let path = CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(path.as_ptr(), &mut stat) } != 0 {
        return None;
    }
    let block_size = if stat.f_frsize == 0 {
        stat.f_bsize
    } else {
        stat.f_frsize
    } as u64;
    let total = block_size.saturating_mul(stat.f_blocks as u64);
    let free = block_size.saturating_mul(stat.f_bfree as u64);
    let available = block_size.saturating_mul(stat.f_bavail as u64);
    Some((total.saturating_sub(free), available))
}

fn natural_device_order(a: &str, b: &str) -> std::cmp::Ordering {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if a[i].is_ascii_digit() && b[j].is_ascii_digit() {
            let (mut end_a, mut end_b) = (i, j);
            while end_a < a.len() && a[end_a].is_ascii_digit() {
                end_a += 1;
            }
            while end_b < b.len() && b[end_b].is_ascii_digit() {
                end_b += 1;
            }
            let number_a = std::str::from_utf8(&a[i..end_a])
                .unwrap()
                .parse::<u64>()
                .unwrap_or(u64::MAX);
            let number_b = std::str::from_utf8(&b[j..end_b])
                .unwrap()
                .parse::<u64>()
                .unwrap_or(u64::MAX);
            match number_a.cmp(&number_b) {
                std::cmp::Ordering::Equal => {}
                other => return other,
            }
            i = end_a;
            j = end_b;
        } else {
            match a[i].cmp(&b[j]) {
                std::cmp::Ordering::Equal => {}
                other => return other,
            }
            i += 1;
            j += 1;
        }
    }
    a.len().cmp(&b.len())
}

pub fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    if bytes < 1000 {
        return format!("{bytes} B");
    }
    let mut size = bytes as f64;
    let mut unit = 0;
    while size >= 1000.0 && unit < UNITS.len() - 1 {
        size /= 1000.0;
        unit += 1;
    }
    format!("{size:.1} {}", UNITS[unit])
}

/// What the Storage page's card says about the internal storage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Summary {
    /// The internal partitions' sizes added up.
    pub total: u64,
    /// What can still be written: the system's own partitions are left
    /// out (read-only, their free space is nobody's).
    pub free: u64,
    /// What the apps take, once every one is measured.
    pub apps: Option<u64>,
}

/// A drive the viewer plugged in: removable, or holding one of devd's
/// volumes.
fn is_external(disk: &Disk, volumes: &[Volume]) -> bool {
    disk.removable
        || disk
            .partitions
            .iter()
            .any(|partition| volumes.iter().any(|volume| volume.id == partition.name))
}

/// The internal storage, `apps` taking what the apps measured.
pub fn internal_summary(inventory: &Inventory, volumes: &[Volume], apps: Option<u64>) -> Summary {
    let mut summary = Summary {
        apps,
        ..Summary::default()
    };
    let partitions = inventory
        .disks
        .iter()
        .filter(|disk| !is_external(disk, volumes))
        .flat_map(|disk| &disk.partitions);
    for partition in partitions {
        summary.total = summary.total.saturating_add(partition.total_bytes);
        // An unmounted partition (the inactive A/B slot) counts as used.
        if !matches!(
            partition.mountpoint.as_deref(),
            Some("/" | "/boot" | "/boot/efi")
        ) {
            summary.free = summary
                .free
                .saturating_add(partition.free_bytes.unwrap_or(0));
        }
    }
    summary.free = summary.free.min(summary.total);
    summary
}

/// The card: "X free of Y", its bar and legend. Until the apps are
/// measured, what's taken is one Used segment.
pub(super) fn summary_data(summary: &Summary) -> StorageOverviewData {
    if summary.total == 0 {
        return StorageOverviewData {
            title: tr!("Internal storage").into(),
            segments: Rc::new(VecModel::<StorageSegment>::default()).into(),
        };
    }
    let used = summary.total - summary.free;
    let parts: Vec<(String, i32, u64)> = match summary.apps.map(|apps| apps.min(used)) {
        Some(apps) => vec![
            (tr!("System"), 0, used - apps),
            (tr!("Apps"), 1, apps),
            (tr!("Free"), 3, summary.free),
        ],
        None => vec![(tr!("Used"), 0, used), (tr!("Free"), 3, summary.free)],
    };
    let mut offset = 0.0;
    let segments = parts
        .into_iter()
        .map(|(label, category, size)| {
            let fraction = (size as f64 / summary.total as f64) as f32;
            let segment = StorageSegment {
                label: label.into(),
                amount: format_size(size).into(),
                category,
                offset,
                fraction,
            };
            offset += fraction;
            segment
        })
        .collect::<Vec<_>>();
    StorageOverviewData {
        title: tr!("{} free of {}", format_size(summary.free), format_size(summary.total))
        .into(),
        segments: Rc::new(VecModel::from(segments)).into(),
    }
}

/// The drives plugged in: a name (volume label, else model) and how full
/// it is ("X free of Y"), or its size when nothing on it is readable.
pub fn external_drives(inventory: &Inventory, volumes: &[Volume]) -> Vec<(String, String)> {
    let mut drives = Vec::new();
    for disk in inventory
        .disks
        .iter()
        .filter(|disk| is_external(disk, volumes))
    {
        let name = disk
            .partitions
            .iter()
            .find_map(|partition| volumes.iter().find(|volume| volume.id == partition.name))
            .and_then(|volume| volume.label.clone())
            .or_else(|| (!disk.model.is_empty()).then(|| disk.model.clone()))
            .unwrap_or_else(|| tr!("USB drive {}", drives.len() + 1));
        let size = disk.partitions.iter().fold(0u64, |size, partition| {
            size.saturating_add(partition.total_bytes)
        });
        let free = disk
            .partitions
            .iter()
            .filter_map(|partition| partition.free_bytes)
            .reduce(u64::saturating_add);
        let value = match free {
            Some(free) => tr!("{} free of {}", format_size(free), format_size(size)),
            None => format_size(size),
        };
        drives.push((name, value));
    }
    drives
}

/// The apps the Storage page lists: by name while any is unmeasured
/// (`sizes` None), so nothing moves under the focus; then largest first.
/// Apps that didn't load take no space of their own: left out.
pub fn app_order<'a>(
    apps: &'a [matte_app::AppInfo],
    sizes: Option<&HashMap<String, u64>>,
) -> Vec<&'a matte_app::AppInfo> {
    let mut list: Vec<_> = apps.iter().filter(|app| app.error.is_none()).collect();
    list.sort_by_cached_key(|app| app.name.to_lowercase());
    if let Some(sizes) = sizes {
        // Stable: equal sizes stay by name.
        list.sort_by_key(|app| std::cmp::Reverse(sizes.get(&app.id).copied().unwrap_or(0)));
    }
    list
}

#[cfg(test)]
mod tests;
