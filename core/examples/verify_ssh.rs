use ssh_build_core::{Auth, Connection, Event, FileAction, Mode, Profile};
use std::io::{Read, Write};
use std::time::{Duration, Instant};

fn wait(connection: &Connection, mut accept: impl FnMut(Event) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(12);
    while Instant::now() < deadline {
        if let Some(event) = connection.poll() {
            if accept(event) {
                return;
            }
        } else {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    panic!("timed out waiting for an SSH event");
}

fn main() {
    let mut args = std::env::args().skip(1);
    let port = args.next().expect("fixture port");
    let count = args.next().expect("fixture auth counter path");
    let profile = Profile::new("127.0.0.1", &port, "fixture").unwrap();
    let connect = |pin, password: &str| {
        Connection::open(
            profile.clone(),
            Auth::password(password.as_bytes().to_vec()),
            pin,
            (80, 24),
        )
        .unwrap()
    };
    let attempts = || {
        std::fs::read_to_string(&count)
            .unwrap()
            .parse::<u32>()
            .unwrap()
    };
    let session = connect(None, "local-fixture-only");
    let mut pin = None;
    wait(&session, |event| match event {
        Event::Trust {
            endpoint,
            fingerprint,
        } => {
            assert_eq!(endpoint, profile.endpoint());
            assert!(fingerprint.starts_with("SHA256:"));
            assert_eq!(
                attempts(),
                0,
                "authenticate only after local trust approval"
            );
            pin = Some(fingerprint);
            assert!(session.trust(true));
            true
        }
        Event::Error { message } => panic!("{message}"),
        _ => false,
    });
    wait(&session, |event| match event {
        Event::Connected { .. } => true,
        Event::Error { message } => panic!("{message}"),
        _ => false,
    });
    assert!(session.resize(101, 31));
    assert!(session.input("中文验证\r".as_bytes().to_vec()));
    let mut output = String::new();
    wait(&session, |event| match event {
        Event::Output { text } => {
            output.push_str(&text);
            output.contains("echo: 中文验证")
        }
        Event::Error { message } => panic!("{message}"),
        _ => false,
    });
    session.start_forward(0, "127.0.0.1", "9876").unwrap();
    let mut local_port = None;
    wait(&session, |event| match event {
        Event::ForwardStatus {
            local_port: port,
            failed,
            message,
        } => {
            assert!(!failed, "{message}");
            local_port = port;
            true
        }
        _ => false,
    });
    let address = ("127.0.0.1", local_port.unwrap());
    let mut tcp = std::net::TcpStream::connect(address).unwrap();
    tcp.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    let message = b"SSH loopback forwarding fixture";
    tcp.write_all(message).unwrap();
    let mut echoed = vec![0; message.len()];
    tcp.read_exact(&mut echoed).unwrap();
    assert_eq!(message.as_slice(), echoed);
    drop(tcp);
    assert!(session.stop_forward());
    wait(&session, |event| {
        matches!(
            event,
            Event::ForwardStatus {
                local_port: None,
                failed: false,
                ..
            }
        )
    });
    assert!(std::net::TcpStream::connect(address).is_err());
    drop(session);
    assert_eq!(attempts(), 1);

    let mismatch = connect(Some("SHA256:changed".into()), "local-fixture-only");
    wait(&mismatch, |event| match event {
        Event::Error { message } => {
            assert!(message.contains("主机指纹已变化"), "{message}");
            true
        }
        Event::Trust { .. } | Event::Connected { .. } => panic!("trusted a changed key"),
        _ => false,
    });
    assert_eq!(
        attempts(),
        1,
        "reject changed host keys before authentication"
    );

    let refused = connect(None, "local-fixture-only");
    wait(&refused, |event| match event {
        Event::Trust { .. } => {
            assert!(refused.trust(false));
            true
        }
        Event::Error { message } => panic!("{message}"),
        _ => false,
    });
    wait(&refused, |event| matches!(event, Event::Closed));
    assert_eq!(
        attempts(),
        1,
        "reject unapproved host keys before authentication"
    );

    let bad_password = connect(pin.clone(), "invalid-fixture-password");
    wait(&bad_password, |event| match event {
        Event::Error { message } => {
            assert!(message.contains("SSH 认证"), "{message}");
            true
        }
        Event::Connected { .. } | Event::Trust { .. } => {
            panic!("unexpected trust/authentication result")
        }
        _ => false,
    });
    assert_eq!(attempts(), 2);
    println!(
        "SSH handshake, SHA-256 approval, PTY echo/resize, UTF-8, local forwarding, changed-key block, refusal and wrong-password checks passed."
    );

    let sftp = Connection::open_mode(
        profile,
        Auth::password(b"local-fixture-only".to_vec()),
        pin,
        (80, 24),
        Mode::Sftp,
    )
    .unwrap();
    wait(&sftp, |event| match event {
        Event::FilesReady { .. } => true,
        Event::Error { message } => panic!("{message}"),
        _ => false,
    });
    let directory = std::path::Path::new(&count).parent().unwrap();
    let path = directory.join("sftp-roundtrip.txt");
    let _ = std::fs::remove_file(&path);
    file_action(
        &sftp,
        FileAction::Download {
            remote: "hello.txt".into(),
            local: path.clone(),
        },
        false,
    );
    assert_eq!(std::fs::read(&path).unwrap(), b"sftp fixture content\n");
    file_action(
        &sftp,
        FileAction::Download {
            remote: "hello.txt".into(),
            local: path.clone(),
        },
        true,
    );
    file_action(&sftp, FileAction::Mkdir("directory".into()), false);
    file_action(
        &sftp,
        FileAction::Upload {
            local: path.clone(),
            remote: "uploaded.txt".into(),
        },
        false,
    );
    let entries = file_action(&sftp, FileAction::List(".".into()), false);
    assert!(entries.iter().any(|name| name == "uploaded.txt"));
    assert!(entries.iter().any(|name| name == "directory"));
    std::fs::remove_file(path).unwrap();
    println!("SFTP listing, download, no-clobber, mkdir and upload passed.");
}

fn file_action(connection: &Connection, action: FileAction, expected_failure: bool) -> Vec<String> {
    assert!(connection.file(action));
    let mut entries = Vec::new();
    wait(connection, |event| match event {
        Event::FileStatus { message, failed } => {
            assert_eq!(failed, expected_failure, "{message}");
            true
        }
        Event::Directory { entries: batch, .. } => {
            entries.extend(batch.into_iter().map(|entry| entry.name));
            false
        }
        Event::Error { message } => panic!("{message}"),
        _ => false,
    });
    entries
}
