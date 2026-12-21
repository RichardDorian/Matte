//! matte-init: PID 1.
//!
//! Does exactly this, in this order:
//! 1. mounts the API filesystems and the data partition listed in the config,
//! 2. sets the hostname, loads the board's kernel modules and makes the
//!    device files their drivers don't (`[[module]]`, `[[node]]`),
//! 3. starts the services listed in /etc/matte/services.toml in file order,
//!    the shell first, so the UI is on screen before anything else,
//! 4. supervises them: restarts with backoff, captures their logs,
//! 5. answers requests on init.sock (status, restart, poweroff, reboot,
//!    the Raspberry Pi's one-time "tryboot" reboot of a system update),
//! 6. shuts down cleanly: TERM in reverse order, KILL stragglers, sync,
//!    remount read-only, then power off or reboot.
//!
//! Not running as PID 1 (development), it only supervises; poweroff/reboot
//! make it exit.

mod config;
mod console;
mod control;
mod devlog;
mod grow;
mod kmod;
mod logs;
mod mounts;
mod services;
mod shutdown;

use config::*;
use control::*;
use kmod::*;
use logs::*;
use mounts::*;
use services::*;
use shutdown::*;

use console::Console;
use serde::Deserialize;
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, Read};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use matte_ipc::*;

struct Service {
    spec: ServiceSpec,
    pid: Option<u32>,
    restarts: u32,
    recent_failures: Vec<Instant>,
    restart_at: Option<Instant>,
    stopping: bool,
    /// A restart asked it to stop: killed if it hasn't by then.
    kill_at: Option<Instant>,
}

enum Control {
    Restart(String),
    Halt(Halt),
}

fn is_pid1() -> bool {
    std::process::id() == 1
}

/// Sent to ourselves by the control thread so the main loop picks up a
/// request at once instead of at its next timeout.
fn wake_signal() -> libc::c_int {
    libc::SIGRTMIN()
}

fn signal_mask() -> libc::sigset_t {
    unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        for s in [
            libc::SIGCHLD,
            libc::SIGTERM,
            libc::SIGINT,
            libc::SIGUSR1,
            libc::SIGUSR2,
            libc::SIGPWR,
            wake_signal(),
        ] {
            libc::sigaddset(&mut set, s);
        }
        set
    }
}

fn main() {
    matte_ipc::logger::init("init");
    let config_path = std::env::args()
        .skip_while(|a| a != "--config")
        .nth(1)
        .unwrap_or_else(|| "/etc/matte/services.toml".into());

    // Block the signals we handle synchronously, before any thread exists.
    let mask = signal_mask();
    unsafe { libc::sigprocmask(libc::SIG_BLOCK, &mask, std::ptr::null_mut()) };

    let cfg: Config = match load_config(&config_path) {
        Ok(c) => c,
        Err(e) => {
            log::error!("{config_path}: {e}");
            if is_pid1() {
                // Nothing sensible to do without a config: keep PID 1 alive so the kernel does not panic.
                loop {
                    std::thread::sleep(Duration::from_secs(3600));
                }
            }
            std::process::exit(1);
        }
    };

    if is_pid1() {
        set_up_system(&cfg);
    }
    let log_dir = log_dir();

    let console = Arc::new(Console::open(is_pid1()));
    let mut services: Vec<Service> = cfg
        .service
        .iter()
        .map(|spec| Service {
            spec: spec.clone(),
            pid: None,
            restarts: 0,
            recent_failures: vec![],
            restart_at: None,
            stopping: false,
            kill_at: None,
        })
        .collect();

    let status = Arc::new(Mutex::new(Status::default()));
    let (tx, rx) = mpsc::channel();
    control_server(tx, status.clone());

    for (i, wait_for) in boot_plan(&cfg.service).into_iter().enumerate() {
        for j in wait_for {
            wait_service(&services[j], Duration::from_secs(5));
        }
        spawn(&mut services[i], &log_dir, &console);
    }

    loop {
        // Wait for a signal (a child exited, a request came in) or the next
        // scheduled restart or kill.
        match wait_signal(&services, &mask) {
            libc::SIGTERM | libc::SIGUSR2 | libc::SIGPWR => {
                shutdown(&mut services, &cfg.mount, Halt::PowerOff)
            }
            libc::SIGINT | libc::SIGUSR1 => shutdown(&mut services, &cfg.mount, Halt::Reboot),
            _ => {}
        }

        // Reap every exited child (services and orphans re-parented to us).
        reap(&mut services);

        for c in rx.try_iter() {
            match c {
                Control::Halt(h) => shutdown(&mut services, &cfg.mount, h),
                Control::Restart(name) => restart(&mut services, &name),
            }
        }

        run_due(&mut services, &log_dir, &console);
        publish(&services, &status);
    }
}

/// Make the system ready for the services, as PID 1: the API filesystems
/// and the data partition, the hostname, the board's modules and nodes.
fn set_up_system(cfg: &Config) {
    early_mounts(cfg);
    make_dirs(&cfg.dir);
    if let Some(h) = &cfg.hostname {
        set_hostname(h);
    }
    log::info!("Matte init {}", env!("CARGO_PKG_VERSION"));
    // Before the shell: it needs the display the modules drive.
    load_modules(&cfg.module);
    make_nodes(&cfg.node);
    // DRM render nodes are designed for unprivileged GPU clients (sandboxed apps
    // with the `gpu` permission). Display nodes (`card*`) remain root-only.
    if let Ok(entries) = std::fs::read_dir("/dev/dri") {
        use std::os::unix::fs::PermissionsExt;
        for entry in entries.flatten() {
            if entry.file_name().to_string_lossy().starts_with("renderD") {
                let _ = std::fs::set_permissions(
                    entry.path(),
                    std::fs::Permissions::from_mode(0o666),
                );
            }
        }
    }
}

/// Where the services' logs go, made if need be (and the run directory).
fn log_dir() -> PathBuf {
    // Development builds keep every boot's logs on the data partition.
    let dev_log = (is_pid1() && devlog::enabled())
        .then(|| devlog::start(Path::new("/data/log")))
        .flatten();
    if let Some(d) = &dev_log {
        log::info!("development build: logs saved in {}", d.display());
    }
    let log_dir = match dev_log {
        Some(d) => d,
        None if is_pid1() => PathBuf::from("/run/log"),
        None => run_dir().join("log"),
    };
    let _ = std::fs::create_dir_all(&log_dir);
    let _ = std::fs::create_dir_all(run_dir());
    log_dir
}

/// Wait for a signal, or until the next scheduled restart or kill: the
/// signal, or -1 at the timeout.
fn wait_signal(services: &[Service], mask: &libc::sigset_t) -> libc::c_int {
    let next = services
        .iter()
        .filter_map(|s| {
            if s.pid.is_none() {
                s.restart_at
            } else {
                s.kill_at
            }
        })
        .min();
    let wait = next
        .map_or(Duration::from_secs(60), |t| {
            t.saturating_duration_since(Instant::now())
        })
        .max(Duration::from_millis(1));
    let timeout = libc::timespec {
        tv_sec: wait.as_secs() as libc::time_t,
        tv_nsec: wait.subsec_nanos() as libc::c_long,
    };
    let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
    unsafe { libc::sigtimedwait(mask, &mut info, &timeout) }
}

/// Reap every exited child: a service is restarted, at once if it was
/// asked to, after its backoff if it failed.
fn reap(services: &mut [Service]) {
    loop {
        let mut wstatus = 0;
        let pid = unsafe { libc::waitpid(-1, &mut wstatus, libc::WNOHANG) };
        if pid <= 0 {
            break;
        }
        if let Some(svc) = services.iter_mut().find(|s| s.pid == Some(pid as u32)) {
            svc.pid = None;
            svc.kill_at = None;
            let how = if libc::WIFSIGNALED(wstatus) {
                format!("killed by signal {}", libc::WTERMSIG(wstatus))
            } else {
                format!("exited with status {}", libc::WEXITSTATUS(wstatus))
            };
            if svc.stopping {
                log::info!("{} stopped ({how})", svc.spec.name);
                svc.stopping = false;
                svc.restart_at = Some(Instant::now());
            } else {
                log::warn!("{} {how}", svc.spec.name);
                svc.restarts += 1;
                schedule_restart(svc);
            }
        }
    }
}

/// Restart a service: asked to stop first if it runs (`run_due` kills it
/// if it doesn't).
fn restart(services: &mut [Service], name: &str) {
    if let Some(svc) = services.iter_mut().find(|s| s.spec.name == name) {
        match svc.pid {
            Some(pid) => {
                svc.stopping = true;
                svc.restarts += 1;
                svc.kill_at = Some(Instant::now() + Duration::from_secs(5));
                unsafe { libc::kill(-(pid as i32), libc::SIGTERM) };
            }
            None => svc.restart_at = Some(Instant::now()),
        }
    }
}

/// Start the services whose restart is due, kill those that ignored a
/// restart's SIGTERM.
fn run_due(services: &mut [Service], log_dir: &Path, console: &Arc<Console>) {
    let now = Instant::now();
    for svc in services.iter_mut() {
        if svc.pid.is_none() && svc.restart_at.is_some_and(|t| now >= t) {
            svc.restart_at = None;
            spawn(svc, log_dir, console);
        }
        // Asked to restart, ignored SIGTERM: killed.
        if let (Some(pid), Some(t)) = (svc.pid, svc.kill_at) {
            if now >= t {
                log::warn!("{} did not stop; killing", svc.spec.name);
                unsafe { libc::kill(-(pid as i32), libc::SIGKILL) };
                svc.kill_at = None;
            }
        }
    }
}

/// Tell the status's subscribers, if it changed.
fn publish(services: &[Service], status: &Mutex<Status>) {
    let st: Vec<ServiceStatus> = services
        .iter()
        .map(|s| ServiceStatus {
            name: s.spec.name.clone(),
            pid: s.pid,
            restarts: s.restarts,
            running: s.pid.is_some(),
        })
        .collect();
    let mut current = status.lock().unwrap();
    if current.services != st {
        current.services = st;
        current.publisher.publish(&InitResponse::Services {
            services: current.services.clone(),
        });
    }
}

#[cfg(test)]
mod tests;
