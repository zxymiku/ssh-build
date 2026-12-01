use ssh_build_core::{Auth, Connection, Event, FileAction, Mode, Profile};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn wait(connection: &Connection, mut accept: impl FnMut(Event) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(18);
    while Instant::now() < deadline {
        if let Some(event) = connection.poll() {
            if accept(event) {
                return;
            }
        } else {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    panic!("timed out waiting for FTP event");
}

fn run_action(connection: &Connection, action: FileAction) -> Vec<String> {
    assert!(connection.file(action));
    let mut entries = Vec::new();
    wait(connection, |event| match event {
        Event::FileStatus { failed, message } => {
            assert!(!failed, "{message}");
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

fn main() {
    let config = std::env::args().nth(1).expect("FTP fixture configuration");
    let folder = Path::new(&config).parent().unwrap();
    let config: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&config).unwrap()).unwrap();
    let ca = PathBuf::from(config["ca"].as_str().unwrap());
    for (label, mode) in [
        ("plain", Mode::Ftp),
        ("explicit", Mode::ExplicitFtps),
        ("implicit", Mode::ImplicitFtps),
    ] {
        let port = config[label].as_u64().unwrap().to_string();
        let connect = |host, ca| {
            Connection::open_with_ca(
                Profile::new(host, &port, "fixture").unwrap(),
                Auth::password(b"local-fixture-only".to_vec()),
                None,
                (80, 24),
                mode,
                ca,
            )
            .unwrap()
        };
        let connection = connect("127.0.0.1", Some(ca.clone()));
        wait(&connection, |event| match event {
            Event::FilesReady { .. } => true,
            Event::Error { message } => panic!("{label}: {message}"),
            _ => false,
        });
        let entries = run_action(&connection, FileAction::List(".".into()));
        assert!(entries.iter().any(|name| name == "hello.txt"));
        let download = folder.join(format!("fixture-{label}.txt"));
        let _ = std::fs::remove_file(&download);
        run_action(
            &connection,
            FileAction::Download {
                remote: "hello.txt".into(),
                local: download.clone(),
            },
        );
        assert_eq!(std::fs::read(&download).unwrap(), b"ftp fixture content\n");
        run_action(&connection, FileAction::Mkdir("new-directory".into()));
        run_action(
            &connection,
            FileAction::Upload {
                local: download.clone(),
                remote: "uploaded.txt".into(),
            },
        );
        let entries = run_action(&connection, FileAction::List(".".into()));
        assert!(entries.iter().any(|name| name == "new-directory"));
        assert!(entries.iter().any(|name| name == "uploaded.txt"));
        if !matches!(mode, Mode::Ftp) {
            for (host, trust) in [("127.0.0.1", None), ("localhost", Some(ca.clone()))] {
                let rejected = connect(host, trust);
                wait(&rejected, |event| match event {
                    Event::FilesReady { .. } => {
                        panic!("accepted an invalid certificate for {host}")
                    }
                    Event::Error { message } => {
                        assert!(message.contains("TLS"), "{message}");
                        true
                    }
                    _ => false,
                });
            }
        }
        println!("{label}: listing, download, mkdir and upload passed");
    }
}
