//! Pulse-Eight USB adapters: serial devices that the kernel's pulse8-cec
//! driver makes into CEC adapters once their tty is handed to it.

use std::fs::OpenOptions;
use std::io::Read;
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::thread::JoinHandle;

/// Pulse-Eight's USB serial adapters, as listed in the kernel CEC guide.
fn is_pulse8(vendor: &str, product: &str) -> bool {
    vendor == "2548" && matches!(product, "1001" | "1002")
}
/// The serio line discipline (N_MOUSE, which serport registers).
const N_SERIO: libc::c_int = 2;
/// _IOW('q', 0x01, unsigned long) and the serio type of the pulse8-cec driver.
const SPIOCSTYPE: libc::c_ulong = 0x4008_7101;
const SERIO_PULSE8_CEC: libc::c_ulong = 0x40;

/// ttyACM devices that are Pulse-Eight adapters.
fn pulse8_ttys() -> Vec<String> {
    let read = |p: &Path, f: &str| {
        std::fs::read_to_string(p.join(f))
            .ok()
            .map(|s| s.trim().to_string())
    };
    let mut v: Vec<String> = std::fs::read_dir("/sys/class/tty")
        .map(|d| {
            d.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.starts_with("ttyACM"))
                .collect()
        })
        .unwrap_or_default();
    v.retain(|n| {
        // device: the USB interface; its parent: the USB device.
        let usb = Path::new("/sys/class/tty").join(n).join("device/..");
        read(&usb, "idVendor")
            .zip(read(&usb, "idProduct"))
            .is_some_and(|(vendor, product)| is_pulse8(&vendor, &product))
    });
    v.sort();
    v
}

/// Hand a Pulse-Eight's tty to the kernel's pulse8-cec driver: raw 9600
/// 8N1, serio line discipline, serio type. The line discipline registers
/// the port during read() and keeps it registered until USB disconnect.
fn attach_pulse8(tty: &str) -> std::io::Result<()> {
    let mut f = OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_NOCTTY)
        .open(format!("/dev/{tty}"))?;
    let fd = f.as_raw_fd();
    let check = |r: libc::c_int| {
        if r < 0 {
            Err(std::io::Error::last_os_error())
        } else {
            Ok(())
        }
    };
    unsafe {
        let mut t: libc::termios = std::mem::zeroed();
        check(libc::tcgetattr(fd, &mut t))?;
        libc::cfmakeraw(&mut t);
        t.c_cflag |= libc::CS8 | libc::CREAD | libc::CLOCAL;
        check(libc::cfsetspeed(&mut t, libc::B9600))?;
        check(libc::tcsetattr(fd, libc::TCSANOW, &t))?;
        check(libc::ioctl(fd, libc::TIOCSETD, &N_SERIO))?;
        check(libc::ioctl(fd, SPIOCSTYPE as _, &SERIO_PULSE8_CEC))?;
    }
    log::info!("{tty}: registering Pulse-Eight USB-CEC port");
    f.read(&mut [0]).map(|_| ())
}

/// Attach the Pulse-Eights that aren't yet, each in its own thread.
/// `attached`: the threads, by tty; each blocking read lasts until the
/// tty hangs up.
pub fn attach_new(attached: &mut Vec<(String, JoinHandle<()>)>) {
    let ttys = pulse8_ttys();
    attached.retain(|(_, worker)| !worker.is_finished());
    for tty in ttys {
        if !attached.iter().any(|(t, _)| *t == tty) {
            let name = tty.clone();
            match std::thread::Builder::new()
                .name(tty.clone())
                .spawn(move || {
                    if let Err(e) = attach_pulse8(&name) {
                        log::warn!("{name}: can't attach the Pulse-Eight adapter: {e}");
                    }
                }) {
                Ok(worker) => attached.push((tty, worker)),
                Err(e) => log::warn!("{tty}: can't start the Pulse-Eight reader: {e}"),
            }
        }
    }
}
