#[test]
fn action_case_labels_are_stable() {
    assert_eq!(CaseKind::Failure.label(), "failure");
    assert_eq!(CaseKind::UndoRedo.label(), "undo-redo");
    assert_eq!(CaseKind::Unavailable.label(), "unavailable");
}

#[test]
fn action_coverage_marks_linux_native_gui_work_deferred() {
    let linux = action_coverage(find_action(
        "linux-ui",
        "drive KDE window focus keyboard pointer canvas hit testing and text input",
    ));
    assert_eq!(linux.status, CoverageStatus::Deferred);
    assert!(linux.tiers.contains(&"ui-linux"));
    assert!(linux.detail.contains("real KDE"));
}

#[test]
fn action_coverage_marks_macos_native_preflight_and_readback_as_runnable() {
    let preflight = action_coverage(find_action("mac-ui", "detect logged-in macOS GUI session"));
    assert_eq!(preflight.status, CoverageStatus::Covered);
    assert_eq!(preflight.tiers, TIERS_UI_MAC);

    let native = action_coverage(find_action(
        "mac-ui",
        "assert menu event loop focus keyboard and pointer delivery",
    ));
    assert_eq!(native.status, CoverageStatus::Covered);
    assert_eq!(native.tiers, TIERS_UI_MAC);
    assert!(native.detail.contains("native mouse/key events"));

    let readback = action_coverage(find_action(
        "mac-ui",
        "verify Metal adapter and viewport render readback",
    ));
    assert_eq!(readback.status, CoverageStatus::Covered);
    assert_eq!(readback.tiers, TIERS_UI_MAC);

    let resize = action_coverage(find_action("mac-ui", "verify viewport resize readback"));
    assert_eq!(resize.status, CoverageStatus::Covered);
    assert_eq!(resize.tiers, TIERS_UI_MAC);
}

#[test]
fn action_coverage_maps_canonical_samples_and_runtime_probe_accurately() {
    let linux_player = action_coverage(find_action("build", "build Linux player"));
    assert_eq!(linux_player.status, CoverageStatus::Deferred);
    assert_eq!(linux_player.tiers, TIERS_NONE);
    assert!(linux_player.detail.contains("samples/core"));
    assert!(linux_player.detail.contains("samples/2d-minimal"));
    assert!(linux_player.detail.contains("samples/3d-minimal"));

    let runtime_window_mouse = action_coverage(find_action(
        "dogfood-runtime",
        "exercise runtime asset server window keyboard and mouse APIs from scripts",
    ));
    assert_eq!(runtime_window_mouse.status, CoverageStatus::Covered);
    assert_eq!(runtime_window_mouse.tiers, TIERS_DOGFOOD_RUNTIME);
    assert!(runtime_window_mouse.detail.contains("samples/3d-minimal"));

    let dogfood_artifacts = action_coverage(find_action(
        "dogfood",
        "step read save load and build Linux and macOS artifacts",
    ));
    assert_eq!(dogfood_artifacts.status, CoverageStatus::Deferred);
    assert_eq!(dogfood_artifacts.tiers, TIERS_DOGFOOD);
    assert!(dogfood_artifacts
        .detail
        .contains("backend client/server conformance"));
    assert!(dogfood_artifacts.detail.contains("samples/core"));

    let ios_sim_smoke = action_coverage(find_action(
        "device-smoke",
        "launch iOS simulator build once",
    ));
    assert_eq!(ios_sim_smoke.status, CoverageStatus::Deferred);
    assert_eq!(ios_sim_smoke.tiers, TIERS_NONE);
    assert!(ios_sim_smoke.detail.contains("samples/2d-minimal"));

    let chess = action_coverage(find_action(
        "dogfood-runtime",
        "compile dogfood chess runtime tests in a separate process",
    ));
    assert_eq!(chess.status, CoverageStatus::Deferred);
    assert_eq!(chess.tiers, TIERS_DOGFOOD_RUNTIME);
    assert!(chess.detail.contains("CoreCLR runtime API probe"));
    assert!(chess.detail.contains("samples/3d-minimal"));
}

#[test]
fn action_coverage_maps_headless_work_to_runnable_tiers() {
    let project = action_coverage(find_action("project", "create project"));
    assert_eq!(project.status, CoverageStatus::Covered);
    assert!(project.tiers.contains(&"editor"));

    let render = action_coverage(find_action("play", "render frame"));
    assert_eq!(render.status, CoverageStatus::Covered);
    assert_eq!(render.tiers, TIERS_GPU_RUNTIME);

    let tilemap = action_coverage(find_action(
        "tilemap",
        "parse tilemap shaders and reject shader contract drift",
    ));
    assert_eq!(tilemap.status, CoverageStatus::Covered);
    assert_eq!(tilemap.tiers, TIERS_TILEMAP);

    let target_validation =
        action_coverage(find_action("build", "reject invalid target or profile"));
    assert_eq!(target_validation.status, CoverageStatus::Covered);
    assert_eq!(target_validation.tiers, TIERS_RELEASE);
}

#[test]
fn every_action_has_explicit_coverage_and_known_tiers() {
    for spec in ACTIONS {
        let coverage = action_coverage(spec);
        assert_ne!(
            coverage.detail, UNMAPPED_COVERAGE_DETAIL,
            "{} / {} has no explicit coverage mapping",
            spec.category, spec.action
        );
        assert!(
            !coverage.detail.is_empty(),
            "{} / {} has no coverage detail",
            spec.category,
            spec.action
        );
        for tier in coverage.tiers {
            VerifyTier::parse(tier).unwrap_or_else(|err| {
                panic!(
                    "{} / {} references unknown verifier tier {tier}: {err}",
                    spec.category, spec.action
                )
            });
        }
    }
}

#[test]
fn actions_json_includes_coverage_status_and_tiers() {
    let value = actions_json();
    let actions = value["actions"].as_array().unwrap();
    assert_eq!(actions.len(), ACTIONS.len());

    let render = actions
        .iter()
        .find(|item| item["category"] == "play" && item["action"] == "render frame")
        .unwrap();
    assert_eq!(render["coverage"]["status"], "covered");
    assert!(render["coverage"]["tiers"]
        .as_array()
        .unwrap()
        .iter()
        .any(|tier| tier.as_str() == Some("gpu-runtime")));

    let linux_ui = actions
        .iter()
        .find(|item| {
            item["category"] == "linux-ui"
                && item["action"] == "launch editor shell and detect window"
        })
        .unwrap();
    assert_eq!(linux_ui["coverage"]["status"], "deferred");
}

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

fn find_action(category: &str, action: &str) -> &'static ActionSpec {
    ACTIONS
        .iter()
        .find(|spec| spec.category == category && spec.action == action)
        .unwrap_or_else(|| panic!("missing action {category} / {action}"))
}
