use super::*;

#[test]
fn parent_aliases_are_rejected_before_resource_copy() {
    let project = TempDir::new().unwrap();
    let payload = TempDir::new().unwrap();
    write(&project.path().join("source"), "replacement");
    write(&payload.path().join("game"), "executable");
    for destination in ["sub/../game", "sub\\..\\game", "../game", "/game", "C:game"] {
        let bundle = BundleSection {
            resources: vec![resource("source", Some(destination))],
            ..Default::default()
        };
        let mut paths = StagedDestinations::new("linux");
        reserve_destination(&mut paths, &payload.path().join("game"), "executable").unwrap();
        assert!(
            stage_resources(project.path(), &bundle, "linux", payload.path(), &mut paths).is_err(),
            "{destination}"
        );
        assert_eq!(
            std::fs::read_to_string(payload.path().join("game")).unwrap(),
            "executable"
        );
    }
}

#[test]
fn file_directory_overlaps_report_both_owners_in_either_order() {
    for (first, second) in [("data", "data/file"), ("data/file", "data")] {
        let mut paths = StagedDestinations::new("linux");
        reserve_destination(&mut paths, Path::new(first), "first owner").unwrap();
        let error = reserve_destination(&mut paths, Path::new(second), "second owner")
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("first owner") && error.contains("second owner"),
            "{error}"
        );
    }
    let mut paths = StagedDestinations::new("linux");
    reserve_directory(&mut paths, Path::new("data"), "directory owner").unwrap();
    reserve_destination(&mut paths, Path::new("data/a"), "first").unwrap();
    reserve_directory(&mut paths, Path::new("data"), "second directory").unwrap();
    reserve_destination(&mut paths, Path::new("data/b"), "second").unwrap();
    assert!(reserve_destination(&mut paths, Path::new("data"), "file owner").is_err());
}

#[test]
fn destination_case_policy_follows_target() {
    for target in ["windows", "macos", "ios", "ios-sim"] {
        let mut paths = StagedDestinations::new(target);
        reserve_destination(&mut paths, Path::new("Game"), "executable").unwrap();
        assert!(
            reserve_destination(&mut paths, Path::new("game"), "resource").is_err(),
            "{target}"
        );
    }
    let mut paths = StagedDestinations::new("linux");
    reserve_destination(&mut paths, Path::new("Game"), "first").unwrap();
    reserve_destination(&mut paths, Path::new("game"), "second").unwrap();
}

#[test]
fn trusted_output_parents_are_normalized_without_applying_target_filename_rules() {
    let mut paths = StagedDestinations::new("windows");
    let output = Path::new("host:checkout/staging/../bundle");
    reserve_destination(&mut paths, &output.join("Game.exe"), "executable").unwrap();
    let error = reserve_destination(
        &mut paths,
        Path::new("host:checkout/bundle/game.exe"),
        "resource",
    )
    .unwrap_err()
    .to_string();
    assert!(error.contains("executable") && error.contains("resource"));

    let mut paths = StagedDestinations::new("linux");
    reserve_destination(&mut paths, Path::new("../../output/game"), "executable").unwrap();
    assert!(
        reserve_destination(
            &mut paths,
            Path::new("../../output/temporary/../game"),
            "resource",
        )
        .is_err()
    );
    reserve_destination(&mut paths, Path::new("../output/game"), "different output").unwrap();
}

#[test]
fn windows_relative_destination_validation_rejects_aliases_and_device_names() {
    let paths = StagedDestinations::new("windows");
    for invalid in [
        "data/config:",
        "data/config?",
        "data/config*",
        "data/config<",
        "data/config>",
        "data/config\"",
        "data/config|",
        "data/config.",
        "data/config ",
        "data/config\u{1f}",
        "data/NUL",
        "data/con.txt",
        "data/PRN.bin",
        "data/AUX.json",
        "data/COM1",
        "data/lpt9.dll",
        "data/COM\u{00b9}.txt",
        "data/LPT\u{00b2}",
        "data/CONIN$",
        "data/CONOUT$",
    ] {
        assert!(
            paths
                .validate_relative_destination(Path::new(invalid))
                .is_err(),
            "{invalid}"
        );
    }
    for valid in [
        "data/config.json",
        "data/COM10",
        "data/lpt0.txt",
        "data/auxiliary",
    ] {
        paths
            .validate_relative_destination(Path::new(valid))
            .unwrap();
    }
    let paths = StagedDestinations::new("linux");
    paths
        .validate_relative_destination(Path::new("data/name:with-colon"))
        .unwrap();
}
