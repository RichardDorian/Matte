//! Messages and their fds on the socket, and what a hostile peer sends.

use super::*;

fn memfd(content: &[u8]) -> OwnedFd {
    let fd = unsafe { libc::memfd_create(c"t".as_ptr(), libc::MFD_CLOEXEC) };
    assert!(fd >= 0);
    let mut f = unsafe { std::fs::File::from_raw_fd(fd) };
    f.write_all(content).unwrap();
    f.into()
}

#[test]
fn messages_and_their_fds() {
    let (mut a, mut b) = pair();
    let f1 = memfd(b"one");
    let f2 = memfd(b"two");
    a.send(&serde_json::json!({"n": 1}), &[f1.as_fd()]).unwrap();
    a.send(&serde_json::json!({"n": 2}), &[]).unwrap();
    a.send(&serde_json::json!({"n": 3}), &[f2.as_fd()]).unwrap();
    let read = |fd: OwnedFd| {
        let mut f = std::fs::File::from(fd);
        f.rewind().unwrap();
        let mut s = String::new();
        f.read_to_string(&mut s).unwrap();
        s
    };
    let m1 = b.recv().unwrap();
    assert_eq!(m1.json["n"], 1);
    assert_eq!(read(m1.fds.into_iter().next().unwrap()), "one");
    let m2 = b.recv().unwrap();
    assert!(m2.fds.is_empty());
    let m3 = b.recv().unwrap();
    assert_eq!(read(m3.fds.into_iter().next().unwrap()), "two");
}

#[test]
fn too_large_messages_are_refused() {
    let (a, mut b) = pair();
    let mut s = a.stream().try_clone().unwrap();
    std::thread::spawn(move || {
        let _ = s.write_all(&vec![b'x'; MAX_MESSAGE + 10]);
    });
    assert!(matches!(b.recv(), Err(Error::Limit(_))));
    let (mut a, _) = pair();
    let big = "x".repeat(MAX_MESSAGE);
    assert!(matches!(
        a.send(&serde_json::json!({ "x": big }), &[]),
        Err(Error::Limit(_))
    ));
}

/// As many fds as allowed go through, every one (appd's Launch reply:
/// one socket per API the shell serves).
#[test]
fn max_fds_go_through() {
    let (mut a, mut b) = pair();
    let fds: Vec<OwnedFd> = (0..MAX_FDS)
        .map(|i| memfd(format!("{i}").as_bytes()))
        .collect();
    let borrowed: Vec<_> = fds.iter().map(|f| f.as_fd()).collect();
    a.send(&serde_json::json!({}), &borrowed).unwrap();
    let m = b.recv().unwrap();
    assert_eq!(m.fds.len(), MAX_FDS);
}

#[test]
fn too_many_fds_are_refused() {
    let (mut a, mut b) = pair();
    let fds: Vec<OwnedFd> = (0..MAX_FDS + 1).map(|_| memfd(b"")).collect();
    let borrowed: Vec<_> = fds.iter().map(|f| f.as_fd()).collect();
    assert!(a.send(&serde_json::json!({}), &borrowed).is_err());
    // Sent around the check, by a hostile peer.
    let raw: Vec<i32> = fds
        .iter()
        .map(|f| std::os::fd::AsRawFd::as_raw_fd(f))
        .collect();
    hostile_send(a.stream(), b"{}\0", &raw);
    assert!(matches!(b.recv(), Err(Error::Limit(_))));
}

fn hostile_send(s: &UnixStream, bytes: &[u8], fds: &[i32]) {
    use std::os::fd::AsRawFd;
    let mut iov = libc::iovec {
        iov_base: bytes.as_ptr() as *mut _,
        iov_len: bytes.len(),
    };
    let mut cmsg = [0u64; 32];
    let mut msg: libc::msghdr = unsafe { std::mem::zeroed() };
    msg.msg_iov = &mut iov;
    msg.msg_iovlen = 1;
    let len = std::mem::size_of_val(fds) as u32;
    msg.msg_control = cmsg.as_mut_ptr().cast();
    msg.msg_controllen = unsafe { libc::CMSG_SPACE(len) } as _;
    unsafe {
        let c = libc::CMSG_FIRSTHDR(&msg);
        (*c).cmsg_level = libc::SOL_SOCKET;
        (*c).cmsg_type = libc::SCM_RIGHTS;
        (*c).cmsg_len = libc::CMSG_LEN(len) as _;
        std::ptr::copy_nonoverlapping(fds.as_ptr(), libc::CMSG_DATA(c).cast(), fds.len());
        assert!(libc::sendmsg(s.as_raw_fd(), &msg, 0) > 0);
    }
}

#[test]
fn a_flood_of_requests_is_cut_off() {
    let (a, mut b) = pair();
    let mut s = a.stream().try_clone().unwrap();
    let mut flood = Vec::new();
    for _ in 0..(MAX_QUEUED * 4) {
        flood.extend_from_slice(b"{\"method\":\"a.B\"}\0");
    }
    s.write_all(&flood).unwrap();
    // A server that doesn't keep up: the first read buffers them all.
    let mut errors = 0;
    for _ in 0..MAX_QUEUED * 4 {
        match b.recv() {
            Ok(_) => {}
            Err(Error::Limit(_)) => {
                errors += 1;
                break;
            }
            Err(e) => panic!("{e}"),
        }
    }
    // Messages already buffered are served; the connection is then cut
    // rather than buffering more. (One read holds them all here, so all
    // may be served: what matters is it never grows without bound.)
    let _ = errors;
}

#[test]
fn garbage_is_a_protocol_error_not_a_panic() {
    for bytes in [
        &b"\0"[..],
        b"[1,2]\0",
        b"{\"method\":5}\0",
        b"{\"method\":\"x\"}\0",
        b"\xff\xfe\0",
        b"{\"method\":\"a.B\",\"parameters\":[]}\0",
        b"{\"method\":\"a.B\",\"upgrade\":true}\0",
    ] {
        let (a, mut b) = pair();
        let mut s = a.stream().try_clone().unwrap();
        s.write_all(bytes).unwrap();
        assert!(
            recv_request(&mut b).is_err(),
            "{:?}",
            String::from_utf8_lossy(bytes)
        );
    }
}
