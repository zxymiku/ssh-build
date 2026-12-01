use ssh_build_core::{Profile, Settings, Transcript};

#[test]
fn normalizes_endpoint_and_validates_inputs() {
    assert_eq!(
        Profile::new(" EXAMPLE.COM. ", "022", "root")
            .unwrap()
            .endpoint(),
        "example.com:22"
    );
    assert_eq!(
        Profile::new("[2001:0DB8::1]", "2222", "root")
            .unwrap()
            .endpoint(),
        "[2001:db8::1]:2222"
    );
    for name in [
        "",
        "ssh://host",
        "foo..com",
        "-foo",
        "host/path",
        "bad name",
        "[x]",
    ] {
        assert!(Profile::new(name, "22", "root").is_err(), "{name}");
    }
    for port in ["0", "65536", "-1", "three"] {
        assert!(
            Profile::new("test.example", port, "root").is_err(),
            "{port}"
        );
    }
    assert!(Profile::new("test.example", "22", "root\u{1b}").is_err());
}

#[test]
fn stores_connections_and_rejects_replacing_host_trust() {
    let directory = std::env::temp_dir().join(format!("ssh-build-test-{}", std::process::id()));
    std::fs::create_dir(&directory).unwrap();
    let path = directory.join("settings.json");
    assert!(Settings::open(&path).unwrap().profiles.is_empty());
    let profile = Profile::new("example.com", "22", "root").unwrap();
    Settings::update(&path, |settings| {
        settings.profiles.push(profile.clone());
        settings.trust(profile.endpoint(), "SHA256:original".into())
    })
    .unwrap();
    assert!(
        Settings::update(&path, |settings| settings
            .trust(profile.endpoint(), "SHA256:changed".into()))
        .is_err()
    );
    let verified = Settings::open(&path).unwrap();
    assert_eq!(verified.profiles, vec![profile.clone()]);
    assert_eq!(
        verified.trusted_hosts.get(&profile.endpoint()).unwrap(),
        "SHA256:original"
    );
    std::fs::remove_file(path).unwrap();
    std::fs::remove_file(directory.join("settings.lock")).unwrap();
    std::fs::remove_dir(directory).unwrap();
}

#[test]
fn transcript_handles_split_controls_and_limits_scrollback() {
    let mut text = Transcript::default();
    text.append("old text\r新内容\u{1b}[");
    text.append("K\r\nhello\u{1b}]52;c;");
    text.append("hidden\u{1b}\\!\r\n");
    assert_eq!(text.render("\n"), "新内容\nhello!\n");
    text.append(&"line\r\n".repeat(5100));
    assert_eq!(text.render("\n").lines().count(), 5000);
    assert!(!text.render("\n").contains("hello"));
}
