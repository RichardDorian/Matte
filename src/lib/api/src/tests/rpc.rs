//! Calls, replies and errors between two ends, and with `varlinkctl`.

use super::*;

fn intent(uri: &str) -> lifecycle::Intent {
    lifecycle::Intent {
        kind: lifecycle::IntentKind::Uri,
        uri: Some(uri.into()),
    }
}

#[test]
fn calls_replies_and_errors() {
    let (mut client, mut server) = pair();
    let t = std::thread::spawn(move || {
        let r = recv_request(&mut server).unwrap();
        assert_eq!(r.method, "dev.mattetv.lifecycle.v1.SendIntent");
        let p: lifecycle::SendIntent = r.params().unwrap();
        assert_eq!(p.intent, intent("x://y"));
        reply_error(
            &mut server,
            &Fault::new(
                lifecycle::ERROR_INVALID_INTENT,
                serde_json::json!({"reason": "no"}),
            ),
        )
        .unwrap();
        let r = recv_request(&mut server).unwrap();
        let e = r.params::<lifecycle::SendIntent>().unwrap_err();
        assert_eq!(e.parameters["parameter"], "intent");
        reply_error(&mut server, &e).unwrap();
        let r = recv_request(&mut server).unwrap();
        assert!(r.more);
        for n in 0..3 {
            reply(
                &mut server,
                &lifecycle::EventReply {
                    event: lifecycle::Event {
                        kind: lifecycle::EventKind::Resume,
                        intent: None,
                    },
                },
                n < 2,
                &[],
            )
            .unwrap();
        }
    });
    let e = call::<_, Empty>(
        &mut client,
        lifecycle::SEND_INTENT,
        &lifecycle::SendIntent {
            intent: intent("x://y"),
        },
        &[],
    )
    .unwrap_err();
    match e {
        CallError::Remote(f) => assert_eq!(f.error, lifecycle::ERROR_INVALID_INTENT),
        e => panic!("{e}"),
    }
    assert!(call::<_, Empty>(
        &mut client,
        lifecycle::SEND_INTENT,
        &serde_json::json!({}),
        &[]
    )
    .is_err());
    send_call(&mut client, lifecycle::EVENTS, &Empty {}, true, &[]).unwrap();
    let mut n = 0;
    loop {
        let r: Reply<lifecycle::EventReply> = recv_reply(&mut client).unwrap();
        n += 1;
        if !r.continues {
            break;
        }
    }
    assert_eq!(n, 3);
    t.join().unwrap();
}

#[test]
fn peer_credentials() {
    let (a, _) = pair();
    let (uid, pid) = a.peer().unwrap();
    assert_eq!(uid, unsafe { libc::getuid() });
    assert_eq!(pid, std::process::id() as i32);
}

/// `varlinkctl` (systemd) talks to our implementation: interop with a
/// real Varlink client.
#[test]
fn varlinkctl_interop() {
    if std::process::Command::new("varlinkctl")
        .arg("--version")
        .output()
        .is_err()
    {
        eprintln!("varlinkctl isn't installed: skipped");
        return;
    }
    let dir = std::env::temp_dir().join(format!("matte-api-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("s.varlink");
    let _ = std::fs::remove_file(&path);
    let l = std::os::unix::net::UnixListener::bind(&path).unwrap();
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            let mut c = Connection::new(s);
            while let Ok(r) = recv_request(&mut c) {
                if builtin(
                    &mut c,
                    &r,
                    "test",
                    &[(lifecycle::INTERFACE, idl::LIFECYCLE)],
                )
                .unwrap()
                {
                    continue;
                }
                if r.method == lifecycle::SEND_INTENT {
                    let p: lifecycle::SendIntent = match r.params() {
                        Ok(p) => p,
                        Err(f) => {
                            reply_error(&mut c, &f).unwrap();
                            continue;
                        }
                    };
                    reply_error(
                        &mut c,
                        &Fault::new(
                            lifecycle::ERROR_INVALID_INTENT,
                            serde_json::json!({ "reason": p.intent.uri }),
                        ),
                    )
                    .unwrap();
                } else {
                    reply_error(&mut c, &Fault::method_not_found(&r.method)).unwrap();
                }
            }
        }
    });
    let addr = format!("unix:{}", path.display());
    let out = std::process::Command::new("varlinkctl")
        .args(["info", &addr])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(text.contains(lifecycle::INTERFACE), "{text}");
    let out = std::process::Command::new("varlinkctl")
        .args(["introspect", &addr, lifecycle::INTERFACE])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(String::from_utf8_lossy(&out.stdout).contains("method RequestQuit"));
    let out = std::process::Command::new("varlinkctl")
        .args([
            "call",
            &addr,
            lifecycle::SEND_INTENT,
            r#"{"intent":{"kind":"uri","uri":"x://y"}}"#,
        ])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("InvalidIntent"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}
