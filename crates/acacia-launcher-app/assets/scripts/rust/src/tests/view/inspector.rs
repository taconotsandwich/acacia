use std::path::PathBuf;

use super::*;

/// A project on engine `0.1.0` with its core and macOS packages, failing
/// `checks`.
fn project(checks: Vec<ProjectCheck>) -> ProjectInfo {
    ProjectInfo {
        name: "game".into(),
        save_name: Some("game".into()),
        path: PathBuf::from("/projects/game"),
        valid: !checks.iter().any(ProjectCheck::blocks_open),
        external: false,
        missing: false,
        status: String::new(),
        engine_version: Some("0.1.0".into()),
        checks,
        requested_engine_packages: vec!["acacia-platform-macos".into()],
        engine_packages: vec!["acacia-core".into(), "acacia-platform-macos".into()],
        platform_targets: vec!["macOS".into()],
        last_opened_unix: None,
    }
}

/// The title and tone of every row `check_rows` gives `project`.
fn tones(project: &ProjectInfo) -> Vec<(&'static str, CheckTone)> {
    check_rows(project)
        .into_iter()
        .map(|row| (row.title, row.tone))
        .collect()
}

#[test]
fn a_clean_project_passes_all_five_check_rows() {
    let project = project(Vec::new());
    let rows = check_rows(&project);
    assert_eq!(
        tones(&project),
        [
            ("Folder", CheckTone::Pass),
            ("Manifest", CheckTone::Pass),
            ("Engine version", CheckTone::Pass),
            ("Packages", CheckTone::Pass),
            ("Platform target", CheckTone::Pass),
        ]
    );
    assert_eq!(rows[2].detail, "Matches this engine, 0.1.0.");
    assert_eq!(rows[4].detail, "macOS");
}

#[test]
fn checks_that_warn_keep_their_row_and_the_rest_pass() {
    let engine = ProjectCheck::EngineVersion {
        project: "0.0.1-other".into(),
        engine: "0.1.0".into(),
    };
    let project = project(vec![engine.clone(), ProjectCheck::NoPlatformTarget]);
    let rows = check_rows(&project);
    assert_eq!(
        tones(&project),
        [
            ("Folder", CheckTone::Pass),
            ("Manifest", CheckTone::Pass),
            ("Engine version differs", CheckTone::Warn),
            ("Packages", CheckTone::Pass),
            ("No platform target", CheckTone::Warn),
        ]
    );
    assert_eq!(rows[2].detail, engine.detail());
}

#[test]
fn a_missing_folder_fails_its_row_and_skips_the_rest() {
    let project = ProjectInfo {
        missing: true,
        engine_version: None,
        requested_engine_packages: Vec::new(),
        engine_packages: Vec::new(),
        platform_targets: Vec::new(),
        ..project(vec![ProjectCheck::FolderMissing])
    };
    let rows = check_rows(&project);
    assert_eq!(
        tones(&project),
        [
            ("Folder missing", CheckTone::Fail),
            ("Manifest", CheckTone::Skipped),
            ("Engine version", CheckTone::Skipped),
            ("Packages", CheckTone::Skipped),
            ("Platform target", CheckTone::Skipped),
        ]
    );
    assert!(
        rows[1..]
            .iter()
            .all(|row| row.detail == "Not checked while the folder is missing.")
    );
}

#[test]
fn a_manifest_that_does_not_load_skips_the_checks_that_read_it() {
    let error = ProjectCheck::ManifestError("expected `]` at line 1".into());
    let project = ProjectInfo {
        engine_version: None,
        requested_engine_packages: Vec::new(),
        engine_packages: Vec::new(),
        platform_targets: Vec::new(),
        ..project(vec![error])
    };
    let rows = check_rows(&project);
    assert_eq!(
        tones(&project),
        [
            ("Folder", CheckTone::Pass),
            ("Manifest error", CheckTone::Fail),
            ("Engine version", CheckTone::Skipped),
            ("Packages", CheckTone::Skipped),
            ("Platform target", CheckTone::Skipped),
        ]
    );
    assert_eq!(rows[1].detail, "expected `]` at line 1");
    assert_eq!(rows[3].detail, "Not checked until the project manifest loads.");
}

#[test]
fn an_unknown_package_skips_the_checks_on_the_resolved_packages() {
    let unknown = ProjectCheck::UnsupportedPackages(vec!["acacia-teleport".into()]);
    let project = ProjectInfo {
        engine_packages: Vec::new(),
        platform_targets: Vec::new(),
        ..project(vec![unknown])
    };
    let rows = check_rows(&project);
    assert_eq!(
        tones(&project),
        [
            ("Folder", CheckTone::Pass),
            ("Manifest", CheckTone::Pass),
            ("Engine version", CheckTone::Skipped),
            ("Package not supported", CheckTone::Fail),
            ("Platform target", CheckTone::Skipped),
        ]
    );
    assert_eq!(rows[2].detail, "Not checked until its packages resolve.");
}

#[test]
fn every_tone_has_a_name_and_a_glyph() {
    let tones = [CheckTone::Pass, CheckTone::Warn, CheckTone::Fail, CheckTone::Skipped];
    assert_eq!(tones.map(CheckTone::name), ["pass", "warn", "fail", "skipped"]);
    assert_eq!(tones.map(CheckTone::glyph), ["✓", "⚠", "✕", "–"]);
}
