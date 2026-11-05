#[test]
fn linux_kde_probe_reports_specific_unavailable_reasons() {
    assert_eq!(
        linux_kde_session_unavailable_from(
            None,
            None,
            Some(OsStr::new("/run/user/1000")),
            Some("KDE"),
            None
        )
        .unwrap(),
        "no DISPLAY or WAYLAND_DISPLAY in this session"
    );
    assert_eq!(
        linux_kde_session_unavailable_from(Some(OsStr::new(":0")), None, None, Some("KDE"), None)
            .unwrap(),
        "no XDG_RUNTIME_DIR for the user session bus"
    );
    assert!(linux_kde_session_unavailable_from(
        Some(OsStr::new(":0")),
        None,
        Some(OsStr::new("/run/user/1000")),
        Some("GNOME"),
        None
    )
    .unwrap()
    .contains("expected KDE"));
    assert!(linux_kde_session_unavailable_from(
        None,
        Some(OsStr::new("wayland-0")),
        Some(OsStr::new("/run/user/1000")),
        Some("KDE"),
        Some("x11")
    )
    .unwrap()
    .contains("expected wayland"));
    assert!(linux_kde_session_unavailable_from(
        None,
        Some(OsStr::new("wayland-0")),
        Some(OsStr::new("/run/user/1000")),
        Some("KDE"),
        Some("wayland")
    )
    .is_none());
    assert!(linux_kde_session_unavailable_from(
        Some(OsStr::new(":0")),
        None,
        Some(OsStr::new("/run/user/1000")),
        Some("KDE"),
        Some("x11")
    )
    .is_none());
}

#[test]
fn macos_probe_reports_specific_unavailable_reasons() {
    assert!(macos_gui_session_unavailable_from(
        Some("127.0.0.1 1 127.0.0.1 2"),
        Some(OsStr::new("/Users/acacia")),
        Some(OsStr::new("/var/folders/t")),
        None
    )
    .unwrap()
    .contains("logged-in macOS GUI session is not visible"));
    assert_eq!(
        macos_gui_session_unavailable_from(
            None,
            None,
            Some(OsStr::new("/var/folders/t")),
            Some(OsStr::new("0x1F5:0x0:0x0"))
        )
        .unwrap(),
        "HOME is not set for the macOS GUI user"
    );
    assert_eq!(
        macos_gui_session_unavailable_from(
            None,
            Some(OsStr::new("/Users/acacia")),
            None,
            Some(OsStr::new("0x1F5:0x0:0x0"))
        )
        .unwrap(),
        "TMPDIR is not set for the macOS GUI user"
    );
    assert!(macos_gui_session_unavailable_from(
        None,
        Some(OsStr::new("/Users/acacia")),
        Some(OsStr::new("/var/folders/t")),
        None
    )
    .unwrap()
    .contains("AppKit"));
    assert!(macos_gui_session_unavailable_from(
        None,
        Some(OsStr::new("/Users/acacia")),
        Some(OsStr::new("/var/folders/t")),
        Some(OsStr::new("0x1F5:0x0:0x0"))
    )
    .is_none());
    assert!(macos_gui_session_unavailable_from(
        Some("127.0.0.1 1 127.0.0.1 2"),
        Some(OsStr::new("/Users/acacia")),
        Some(OsStr::new("/var/folders/t")),
        Some(OsStr::new("0x1F5:0x0:0x0"))
    )
    .is_none());
}

#[test]
fn program_lookup_reports_missing_helpers() {
    let temp = tempfile::tempdir().unwrap();
    let helper = temp.path().join("helper");
    std::fs::write(&helper, "#!/bin/sh\n").unwrap();

    assert!(program_exists_in_path(
        "helper",
        &std::env::join_paths([temp.path()]).unwrap()
    ));
    assert!(!program_exists_in_path(
        "missing",
        &std::env::join_paths([temp.path()]).unwrap()
    ));
    assert_eq!(
        missing_programs_in_path(
            &["helper", "missing"],
            &std::env::join_paths([temp.path()]).unwrap()
        ),
        vec!["missing"]
    );
}
