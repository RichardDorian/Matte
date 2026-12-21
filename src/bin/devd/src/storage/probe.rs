//! What is on a block device: its filesystem and label, read from the
//! device's first bytes.

use std::fs::File;
use std::io;
use std::os::unix::fs::FileExt;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Probe {
    /// Kernel filesystem name for the ones we can mount (vfat, exfat, ntfs3,
    /// ext4); a descriptive name for the others (btrfs, swap, ...).
    pub fstype: String,
    pub label: Option<String>,
}

/// Bytes needed from the start of the device to recognise every format below
/// (the btrfs superblock magic is at 64 KiB + 64).
pub const PROBE_LEN: usize = 0x10048;

fn at(b: &[u8], off: usize, len: usize) -> Option<&[u8]> {
    b.get(off..off + len)
}

fn u16le(b: &[u8], off: usize) -> Option<u16> {
    Some(u16::from_le_bytes(at(b, off, 2)?.try_into().ok()?))
}

fn u32le(b: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_le_bytes(at(b, off, 4)?.try_into().ok()?))
}

fn text_label(raw: &[u8]) -> Option<String> {
    let s = String::from_utf8_lossy(raw);
    let s = s.trim_end_matches(['\0', ' ']).trim();
    (!s.is_empty() && s != "NO NAME").then(|| s.to_string())
}

/// Identify the filesystem from the first [`PROBE_LEN`] bytes. `read_at`
/// fetches more of the device when a format keeps its label elsewhere
/// (exFAT).
pub fn probe(head: &[u8], read_at: impl Fn(u64, &mut [u8]) -> io::Result<()>) -> Option<Probe> {
    let p = |fstype: &str, label: Option<String>| {
        Some(Probe {
            fstype: fstype.into(),
            label,
        })
    };
    // ext2/3/4: one driver mounts all three.
    if u16le(head, 1024 + 0x38) == Some(0xEF53) {
        return p("ext4", at(head, 1024 + 0x78, 16).and_then(text_label));
    }
    if at(head, 3, 8) == Some(b"EXFAT   ") {
        return p("exfat", exfat_label(head, read_at));
    }
    if at(head, 3, 8) == Some(b"NTFS    ") {
        // The NTFS label lives in the $Volume MFT record; not worth parsing.
        return p("ntfs3", None);
    }
    if at(head, 510, 2) == Some(&[0x55, 0xAA]) {
        if at(head, 82, 5) == Some(b"FAT32") {
            return p("vfat", at(head, 71, 11).and_then(text_label));
        }
        if at(head, 54, 3) == Some(b"FAT") {
            return p("vfat", at(head, 43, 11).and_then(text_label));
        }
    }
    if at(head, 0, 4) == Some(b"hsqs") {
        return p("squashfs", None);
    }
    if at(head, 0, 4) == Some(b"XFSB") {
        return p("xfs", at(head, 108, 12).and_then(text_label));
    }
    if at(head, 0x10040, 8) == Some(b"_BHRfS_M") {
        return p("btrfs", None);
    }
    if at(head, 4096 - 10, 10) == Some(b"SWAPSPACE2") {
        return p("swap", None);
    }
    // Optical discs. UDF first: DVDs carry an ISO 9660 bridge next to it,
    // with shorter names.
    if is_udf(head) {
        return p("udf", udf_label(read_at));
    }
    if at(head, ISO_PVD + 1, 5) == Some(b"CD001") {
        return p("iso9660", at(head, ISO_PVD + 40, 32).and_then(text_label));
    }
    None
}

/// Where an ISO 9660 / UDF volume recognition sequence starts (sector 16
/// of 2048 bytes), and the ISO 9660 primary volume descriptor with it.
const ISO_PVD: usize = 32768;
const SECTOR: usize = 2048;

/// UDF: its volume recognition sequence (sectors from 16 on) has an NSR02
/// or NSR03 descriptor.
fn is_udf(head: &[u8]) -> bool {
    (0..16).any(|i| {
        matches!(
            at(head, ISO_PVD + i * SECTOR + 1, 5),
            Some(b"NSR02") | Some(b"NSR03")
        )
    })
}

/// A UDF "dstring": its first byte says 8-bit or UTF-16BE characters,
/// its last how many bytes are used.
fn dstring(d: &[u8]) -> Option<String> {
    let used = (*d.last()? as usize).min(d.len() - 1);
    if used < 2 {
        return None;
    }
    let s = match d[0] {
        8 => d[1..used].iter().map(|&c| c as char).collect(),
        16 => {
            let units: Vec<u16> = d[1..used]
                .chunks_exact(2)
                .map(|c| u16::from_be_bytes([c[0], c[1]]))
                .collect();
            String::from_utf16_lossy(&units)
        }
        _ => return None,
    };
    let s = s.trim_end_matches(['\0', ' ']).trim();
    (!s.is_empty()).then(|| s.to_string())
}

/// The UDF volume's name: its logical volume identifier (what other
/// systems show), else the primary volume descriptor's. Both are in the
/// main volume descriptor sequence the anchor at sector 256 points to.
fn udf_label(read_at: impl Fn(u64, &mut [u8]) -> io::Result<()>) -> Option<String> {
    let mut anchor = [0u8; 32];
    read_at(256 * SECTOR as u64, &mut anchor).ok()?;
    if u16le(&anchor, 0)? != 2 {
        return None;
    }
    let len = (u32le(&anchor, 16)? as usize).min(32 * SECTOR);
    let loc = u32le(&anchor, 20)? as u64;
    let mut vds = vec![0u8; len - len % SECTOR];
    read_at(loc * SECTOR as u64, &mut vds).ok()?;
    let mut primary = None;
    for d in vds.chunks_exact(SECTOR) {
        match u16le(d, 0)? {
            // Logical volume descriptor.
            6 => {
                if let Some(l) = at(d, 84, 128).and_then(dstring) {
                    return Some(l);
                }
            }
            // Primary volume descriptor.
            1 => primary = at(d, 24, 32).and_then(dstring),
            // Terminating descriptor.
            8 => break,
            _ => {}
        }
    }
    primary
}

/// exFAT keeps its label as a "volume label" entry (type 0x83) in the root
/// directory.
fn exfat_label(head: &[u8], read_at: impl Fn(u64, &mut [u8]) -> io::Result<()>) -> Option<String> {
    let heap = u32le(head, 88)? as u64;
    let root = u32le(head, 96)? as u64;
    let bps = *head.get(108)? as u32;
    let spc = *head.get(109)? as u32;
    if !(9..=12).contains(&bps) || spc > 25 || root < 2 {
        return None;
    }
    let cluster = (1u64 << (bps + spc)).min(64 * 1024) as usize;
    let off = (heap + ((root - 2) << spc)) << bps;
    let mut buf = vec![0u8; cluster];
    read_at(off, &mut buf).ok()?;
    for e in buf.chunks_exact(32) {
        match e[0] {
            0x00 => break,
            0x83 => {
                let n = (e[1] as usize).min(11);
                let units: Vec<u16> = (0..n)
                    .map(|i| u16::from_le_bytes([e[2 + 2 * i], e[3 + 2 * i]]))
                    .collect();
                let s = String::from_utf16_lossy(&units);
                return (!s.trim().is_empty()).then(|| s.trim().to_string());
            }
            _ => {}
        }
    }
    None
}

pub(super) fn probe_device(dev: &Path) -> io::Result<Option<Probe>> {
    let f = File::open(dev)?;
    let mut head = vec![0u8; PROBE_LEN];
    // Short devices (tiny partitions) just leave the tail zeroed.
    let mut got = 0;
    while got < head.len() {
        match f.read_at(&mut head[got..], got as u64)? {
            0 => break,
            n => got += n,
        }
    }
    Ok(probe(&head, |off, buf| f.read_exact_at(buf, off)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn no_read(_: u64, _: &mut [u8]) -> io::Result<()> {
        Err(io::ErrorKind::UnexpectedEof.into())
    }

    fn head() -> Vec<u8> {
        vec![0u8; PROBE_LEN]
    }

    #[test]
    fn probes_ext4_with_label() {
        let mut b = head();
        b[1024 + 0x38..1024 + 0x3a].copy_from_slice(&0xEF53u16.to_le_bytes());
        b[1024 + 0x78..1024 + 0x7c].copy_from_slice(b"data");
        assert_eq!(
            probe(&b, no_read),
            Some(Probe {
                fstype: "ext4".into(),
                label: Some("data".into())
            })
        );
    }

    #[test]
    fn probes_fat32_and_fat16() {
        let mut b = head();
        b[510] = 0x55;
        b[511] = 0xAA;
        b[82..90].copy_from_slice(b"FAT32   ");
        b[71..82].copy_from_slice(b"MOVIES     ");
        assert_eq!(
            probe(&b, no_read),
            Some(Probe {
                fstype: "vfat".into(),
                label: Some("MOVIES".into())
            })
        );

        let mut b = head();
        b[510] = 0x55;
        b[511] = 0xAA;
        b[54..62].copy_from_slice(b"FAT16   ");
        b[43..54].copy_from_slice(b"NO NAME    ");
        assert_eq!(
            probe(&b, no_read),
            Some(Probe {
                fstype: "vfat".into(),
                label: None
            })
        );
    }

    #[test]
    fn mbr_alone_is_not_a_filesystem() {
        let mut b = head();
        b[510] = 0x55;
        b[511] = 0xAA;
        assert_eq!(probe(&b, no_read), None);
    }

    #[test]
    fn probes_exfat_label_from_root_directory() {
        let mut b = head();
        b[3..11].copy_from_slice(b"EXFAT   ");
        b[88..92].copy_from_slice(&64u32.to_le_bytes()); // cluster heap at sector 64
        b[96..100].copy_from_slice(&4u32.to_le_bytes()); // root dir in cluster 4
        b[108] = 9; // 512-byte sectors
        b[109] = 3; // 8 sectors per cluster
        let root_off = (64 + (2 << 3)) << 9;
        let mut dev = vec![0u8; root_off + 4096];
        dev[root_off + 32] = 0x83;
        dev[root_off + 33] = 4;
        for (i, ch) in "Trip".encode_utf16().enumerate() {
            dev[root_off + 34 + 2 * i..root_off + 36 + 2 * i].copy_from_slice(&ch.to_le_bytes());
        }
        dev[root_off] = 0x81; // allocation bitmap entry before the label
        let read = |off: u64, buf: &mut [u8]| {
            buf.copy_from_slice(&dev[off as usize..off as usize + buf.len()]);
            Ok(())
        };
        assert_eq!(
            probe(&b, read),
            Some(Probe {
                fstype: "exfat".into(),
                label: Some("Trip".into())
            })
        );
    }

    #[test]
    fn probes_iso9660_with_its_label() {
        let mut b = head();
        b[ISO_PVD] = 1;
        b[ISO_PVD + 1..ISO_PVD + 6].copy_from_slice(b"CD001");
        b[ISO_PVD + 40..ISO_PVD + 72].copy_from_slice(b"HOLIDAYS_2024                   ");
        assert_eq!(
            probe(&b, no_read),
            Some(Probe {
                fstype: "iso9660".into(),
                label: Some("HOLIDAYS_2024".into())
            })
        );
    }

    #[test]
    fn probes_udf_before_its_iso9660_bridge() {
        // A bridge disc: ISO 9660's descriptors, then UDF's recognition
        // sequence (BEA01, NSR02, TEA01).
        let mut b = head();
        b[ISO_PVD + 1..ISO_PVD + 6].copy_from_slice(b"CD001");
        for (i, id) in [b"BEA01", b"NSR02", b"TEA01"].iter().enumerate() {
            let at = ISO_PVD + (i + 2) * SECTOR + 1;
            b[at..at + 5].copy_from_slice(*id);
        }
        // Its anchor at sector 256 points to a volume descriptor sequence
        // at sector 32: a primary descriptor, a logical volume descriptor
        // naming it in UTF-16, the end.
        let mut disc = vec![0u8; 300 * SECTOR];
        disc[256 * SECTOR..256 * SECTOR + 2].copy_from_slice(&2u16.to_le_bytes());
        disc[256 * SECTOR + 16..256 * SECTOR + 20]
            .copy_from_slice(&(3 * SECTOR as u32).to_le_bytes());
        disc[256 * SECTOR + 20..256 * SECTOR + 24].copy_from_slice(&32u32.to_le_bytes());
        let pvd = 32 * SECTOR;
        disc[pvd..pvd + 2].copy_from_slice(&1u16.to_le_bytes());
        disc[pvd + 24] = 8;
        disc[pvd + 25..pvd + 31].copy_from_slice(b"SHORT_");
        disc[pvd + 24 + 31] = 7;
        let lvd = 33 * SECTOR;
        disc[lvd..lvd + 2].copy_from_slice(&6u16.to_le_bytes());
        disc[lvd + 84] = 16;
        let name: Vec<u8> = "Copper Coast"
            .encode_utf16()
            .flat_map(|u| u.to_be_bytes())
            .collect();
        disc[lvd + 85..lvd + 85 + name.len()].copy_from_slice(&name);
        disc[lvd + 84 + 127] = 1 + name.len() as u8;
        disc[34 * SECTOR..34 * SECTOR + 2].copy_from_slice(&8u16.to_le_bytes());
        let read_at = |off: u64, buf: &mut [u8]| {
            let off = off as usize;
            buf.copy_from_slice(&disc[off..off + buf.len()]);
            Ok(())
        };
        assert_eq!(
            probe(&b, read_at),
            Some(Probe {
                fstype: "udf".into(),
                label: Some("Copper Coast".into())
            })
        );
    }

    #[test]
    fn recognises_formats_it_will_not_mount() {
        let mut b = head();
        b[0..4].copy_from_slice(b"hsqs");
        assert_eq!(probe(&b, no_read).unwrap().fstype, "squashfs");
        let mut b = head();
        b[4086..4096].copy_from_slice(b"SWAPSPACE2");
        assert_eq!(probe(&b, no_read).unwrap().fstype, "swap");
    }
}
