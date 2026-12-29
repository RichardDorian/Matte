//! `dev.mattetv.wakelock.v1` (decision 0071): a connection's wakelock, which
//! goes with it.

use super::*;
use matte_api::wakelock::{self, Kind};
use matte_ipc::app::{Wakelock, WakelockRequest};
use std::sync::atomic::AtomicU64;

/// Tells the connections' wakelocks from one another.
static NEXT: AtomicU64 = AtomicU64::new(1);

pub(super) fn serve_wakelock(s: UnixStream, generation: u64, sink: &Sink) {
    let lock = NEXT.fetch_add(1, Ordering::Relaxed);
    let mut held = None;
    let mut set = |kind: Option<Wakelock>| {
        if kind != held {
            held = kind;
            sink(Update::App {
                generation,
                req: Box::new(AppRequest::Wakelock(WakelockRequest { lock, kind })),
            });
        }
    };
    let mut c = Connection::new(s);
    while let Ok(req) = rpc::recv_request(&mut c) {
        let known = [(wakelock::INTERFACE, idl::WAKELOCK)];
        if rpc::builtin(&mut c, &req, "shell", &known).unwrap_or(true) {
            continue;
        }
        let r = match req.method.as_str() {
            wakelock::ACQUIRE => req.params::<wakelock::Acquire>().map(|p| {
                Some(match p.kind {
                    Kind::Screen => Wakelock::Screen,
                    Kind::System => Wakelock::System,
                })
            }),
            wakelock::RELEASE => Ok(None),
            m => Err(Fault::method_not_found(m)),
        };
        let sent = match r {
            Ok(kind) => {
                set(kind);
                rpc::reply(&mut c, &Empty {}, false, &[])
            }
            Err(f) => rpc::reply_error(&mut c, &f),
        };
        if sent.is_err() {
            break;
        }
    }
    // The app let go of the connection, or died.
    set(None);
}
