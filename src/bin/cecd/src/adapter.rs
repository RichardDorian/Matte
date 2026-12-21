//! A CEC adapter, through the kernel's /dev/cec* ioctls.

use crate::msg::format_pa;
use std::fs::{File, OpenOptions};
use std::os::fd::AsRawFd;

const CEC_ADAP_G_CAPS: libc::c_ulong = 0xc04c6100;
const CEC_ADAP_G_PHYS_ADDR: libc::c_ulong = 0x80026101;
const CEC_ADAP_S_PHYS_ADDR: libc::c_ulong = 0x40026102;
const CEC_ADAP_G_LOG_ADDRS: libc::c_ulong = 0x805c6103;
const CEC_ADAP_S_LOG_ADDRS: libc::c_ulong = 0xc05c6104;
const CEC_TRANSMIT: libc::c_ulong = 0xc0386105;
const CEC_RECEIVE: libc::c_ulong = 0xc0386106;
const CEC_S_MODE: libc::c_ulong = 0x40046109;
const CEC_DQEVENT: libc::c_ulong = 0xc0506107;
pub const CEC_EVENT_STATE_CHANGE: u32 = 1;
const CEC_MODE_INITIATOR: u32 = 1;
const CEC_MODE_FOLLOWER: u32 = 0x10;

#[repr(C)]
struct CecCaps {
    driver: [u8; 32],
    name: [u8; 32],
    available_log_addrs: u32,
    capabilities: u32,
    version: u32,
}

#[repr(C)]
struct CecLogAddrs {
    log_addr: [u8; 4],
    log_addr_mask: u16,
    cec_version: u8,
    num_log_addrs: u8,
    vendor_id: u32,
    flags: u32,
    osd_name: [u8; 15],
    primary_device_type: [u8; 4],
    log_addr_type: [u8; 4],
    all_device_types: [u8; 4],
    features: [[u8; 12]; 4],
    _pad: u8,
}

#[repr(C)]
#[derive(Default)]
struct CecMsg {
    tx_ts: u64,
    rx_ts: u64,
    len: u32,
    timeout: u32,
    sequence: u32,
    flags: u32,
    msg: [u8; 16],
    reply: u8,
    rx_status: u8,
    tx_status: u8,
    tx_arb_lost_cnt: u8,
    tx_nack_cnt: u8,
    tx_low_drive_cnt: u8,
    tx_error_cnt: u8,
    _pad: u8,
}

const _: () = assert!(std::mem::size_of::<CecCaps>() == 76);
const _: () = assert!(std::mem::size_of::<CecLogAddrs>() == 92);
const _: () = assert!(std::mem::size_of::<CecMsg>() == 56);

pub struct Adapter {
    pub file: File,
    pub name: String,
    pub pulse8: bool,
}

impl Adapter {
    fn ioctl<T>(&self, req: libc::c_ulong, arg: &mut T) -> std::io::Result<()> {
        if unsafe { libc::ioctl(self.file.as_raw_fd(), req as _, arg as *mut T) } < 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(())
    }

    pub fn open(path: &str) -> std::io::Result<Self> {
        let file = OpenOptions::new().read(true).write(true).open(path)?;
        let mut a = Self {
            file,
            name: String::new(),
            pulse8: false,
        };
        let mut caps: CecCaps = unsafe { std::mem::zeroed() };
        a.ioctl(CEC_ADAP_G_CAPS, &mut caps)?;
        let cstr = |b: &[u8]| {
            String::from_utf8_lossy(&b[..b.iter().position(|&c| c == 0).unwrap_or(b.len())])
                .into_owned()
        };
        let driver = cstr(&caps.driver);
        a.name = format!("{} ({driver})", cstr(&caps.name));
        a.pulse8 = driver == "pulse8-cec";
        let mut mode = CEC_MODE_INITIATOR | CEC_MODE_FOLLOWER;
        a.ioctl(CEC_S_MODE, &mut mode)?;
        Ok(a)
    }

    pub fn claim_playback(&self) -> std::io::Result<()> {
        let mut la: CecLogAddrs = unsafe { std::mem::zeroed() };
        la.cec_version = 6; // CEC 2.0
        la.num_log_addrs = 1;
        la.vendor_id = 0xffffff; // none
        la.osd_name[..5].copy_from_slice(b"Matte");
        la.primary_device_type[0] = 4; // playback
        la.log_addr_type[0] = 3; // playback
        la.all_device_types[0] = 0x10; // playback
        self.ioctl(CEC_ADAP_S_LOG_ADDRS, &mut la)
    }

    pub fn logical_address(&self) -> Option<u8> {
        let mut got: CecLogAddrs = unsafe { std::mem::zeroed() };
        self.ioctl(CEC_ADAP_G_LOG_ADDRS, &mut got).ok()?;
        (got.num_log_addrs > 0 && got.log_addr[0] != 0xff).then_some(got.log_addr[0])
    }

    pub fn physical_address(&self) -> Option<u16> {
        let mut pa: u16 = 0xffff;
        self.ioctl(CEC_ADAP_G_PHYS_ADDR, &mut pa).ok()?;
        (pa != 0xffff).then_some(pa)
    }

    pub fn configure_pulse8_address(&self) {
        if !self.pulse8 {
            return;
        }
        let Ok(connectors) = std::fs::read_dir("/sys/class/drm") else {
            return;
        };
        let addresses = connectors.flatten().filter_map(|entry| {
            let path = entry.path();
            let status = std::fs::read_to_string(path.join("status")).ok()?;
            if status.trim() != "connected" {
                return None;
            }
            address_from_edid(&std::fs::read(path.join("edid")).ok()?)
        });
        if let Some(mut address) = changed_address(self.physical_address(), addresses) {
            match self.ioctl(CEC_ADAP_S_PHYS_ADDR, &mut address) {
                Ok(()) => log::info!("{}: physical address {}", self.name, format_pa(address)),
                Err(e) => log::warn!("{}: cannot set physical address: {e}", self.name),
            }
        }
    }

    pub fn transmit(&self, bytes: &[u8]) -> std::io::Result<()> {
        let mut m = CecMsg {
            len: bytes.len() as u32,
            timeout: 1000,
            ..Default::default()
        };
        m.msg[..bytes.len()].copy_from_slice(bytes);
        self.ioctl(CEC_TRANSMIT, &mut m)?;
        // tx_status bit 0 = OK
        if m.tx_status & 1 == 0 {
            return Err(std::io::Error::other(format!(
                "transmit failed (status {:#x})",
                m.tx_status
            )));
        }
        Ok(())
    }

    /// The next message, once `poll` said one is there (the timeout only
    /// guards against a message taken meanwhile).
    pub fn receive(&self) -> std::io::Result<Vec<u8>> {
        let mut m = CecMsg {
            timeout: 100,
            ..Default::default()
        };
        self.ioctl(CEC_RECEIVE, &mut m)?;
        Ok(m.msg[..(m.len as usize).min(16)].to_vec())
    }

    /// The next adapter event, once `poll` said one is there (POLLPRI):
    /// its type (`CEC_EVENT_STATE_CHANGE`...).
    pub fn event(&self) -> std::io::Result<u32> {
        // struct cec_event: u64 ts, u32 event, u32 flags, 64 bytes of payload.
        let mut ev = [0u32; 20];
        self.ioctl(CEC_DQEVENT, &mut ev)?;
        Ok(ev[2])
    }
}

/// Keep the last address while the TV is off or several outputs could
/// be the one connected to the adapter.
fn changed_address(current: Option<u16>, mut displays: impl Iterator<Item = u16>) -> Option<u16> {
    let address = displays.next()?;
    (current != Some(address) && displays.next().is_none()).then_some(address)
}

fn address_from_edid(bytes: &[u8]) -> Option<u16> {
    let edid = matte_display::edid::parse(bytes).ok()?;
    let digits = edid.cta?.hdmi?.physical_address;
    let address = digits
        .into_iter()
        .fold(0, |address, digit| (address << 4) | u16::from(digit));
    (!matches!(address, 0 | 0xffff)).then_some(address)
}

pub fn find_adapter() -> Option<String> {
    let mut v: Vec<String> = std::fs::read_dir("/dev")
        .ok()?
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("cec"))
        .map(|n| format!("/dev/{n}"))
        .collect();
    v.sort();
    v.into_iter().next()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refreshes_only_unambiguous_changed_addresses() {
        assert_eq!(changed_address(None, [0x1000].into_iter()), Some(0x1000));
        assert_eq!(
            changed_address(Some(0x1000), [0x2000].into_iter()),
            Some(0x2000)
        );
        assert_eq!(changed_address(Some(0x1000), [0x1000].into_iter()), None);
        assert_eq!(changed_address(Some(0x1000), [].into_iter()), None);
        assert_eq!(
            changed_address(Some(0x1000), [0x2000, 0x3000].into_iter()),
            None
        );
    }

    #[test]
    fn reads_physical_address_from_hdmi_edid() {
        let edid = include_bytes!("../../../../external/board/qemu/firmware/edid/matte-tv.bin");
        assert_eq!(address_from_edid(edid), Some(0x1000));
        assert_eq!(address_from_edid(&edid[..128]), None);
        assert_eq!(address_from_edid(&[]), None);
    }
}
