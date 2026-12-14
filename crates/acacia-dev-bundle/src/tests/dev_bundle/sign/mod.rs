use super::*;

const APPLE_DEV: &str = "  1) B5A10BD3093B1807B8D8713C8BD8B1C37CBDD5DE \"Apple Development: SU HSIN YU (2SFXVAAG2Q)\"";

#[test]
fn parses_a_single_apple_development_identity() {
    let output = format!("{APPLE_DEV}\n     1 valid identities found\n");
    assert_eq!(
        parse_codesigning_identities(&output),
        vec!["B5A10BD3093B1807B8D8713C8BD8B1C37CBDD5DE".to_string()]
    );
}

#[test]
fn parses_multiple_apple_development_identities() {
    let output = format!(
        "{APPLE_DEV}\n  2) 1111111111111111111111111111111111111111 \"Apple Development: Someone Else (ABCDE12345)\"\n     2 valid identities found\n"
    );
    assert_eq!(
        parse_codesigning_identities(&output),
        vec![
            "B5A10BD3093B1807B8D8713C8BD8B1C37CBDD5DE".to_string(),
            "1111111111111111111111111111111111111111".to_string(),
        ]
    );
}

#[test]
fn ignores_non_apple_development_identities() {
    let output = "  1) ABCDEF0123456789ABCDEF0123456789ABCDEF01 \"Developer ID Application: Acacia (TEAMID1234)\"\n     1 valid identities found\n";
    assert!(parse_codesigning_identities(output).is_empty());
}

#[test]
fn ignores_malformed_lines_and_the_summary_line() {
    let output = format!(
        "this is not an identity line\n  ) missing hash \"Apple Development: X\"\n  1) tooshort \"Apple Development: Y\"\n  1) ZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZ \"Apple Development: Non Hex\"\n{APPLE_DEV}\n     1 valid identities found\n"
    );
    assert_eq!(
        parse_codesigning_identities(&output),
        vec!["B5A10BD3093B1807B8D8713C8BD8B1C37CBDD5DE".to_string()]
    );
}

#[test]
fn resolves_no_identities_to_none() {
    assert_eq!(parse_codesigning_identities(""), Vec::<String>::new());
}

#[test]
fn env_override_wins_over_detected() {
    let detected = vec!["B5A10BD3093B1807B8D8713C8BD8B1C37CBDD5DE".to_string()];
    assert_eq!(
        resolve_signing_identity(Some("Developer ID Application: Acacia"), &detected),
        Some("Developer ID Application: Acacia".to_string())
    );
}

#[test]
fn dash_and_empty_env_override_opt_out() {
    let detected = vec!["B5A10BD3093B1807B8D8713C8BD8B1C37CBDD5DE".to_string()];
    assert_eq!(resolve_signing_identity(Some("-"), &detected), None);
    assert_eq!(resolve_signing_identity(Some(""), &detected), None);
}

#[test]
fn a_lone_detected_identity_is_used() {
    let detected = vec!["B5A10BD3093B1807B8D8713C8BD8B1C37CBDD5DE".to_string()];
    assert_eq!(
        resolve_signing_identity(None, &detected),
        Some("B5A10BD3093B1807B8D8713C8BD8B1C37CBDD5DE".to_string())
    );
}

#[test]
fn zero_or_multiple_detected_identities_resolve_to_none() {
    assert_eq!(resolve_signing_identity(None, &[]), None);
    let two = vec![
        "B5A10BD3093B1807B8D8713C8BD8B1C37CBDD5DE".to_string(),
        "1111111111111111111111111111111111111111".to_string(),
    ];
    assert_eq!(resolve_signing_identity(None, &two), None);
}

#[test]
fn only_an_unpicked_choice_among_several_identities_warns() {
    let one = vec!["B5A10BD3093B1807B8D8713C8BD8B1C37CBDD5DE".to_string()];
    let two = vec![one[0].clone(), "1111111111111111111111111111111111111111".to_string()];
    assert_eq!(
        ambiguous_identity_warning(None, &two).as_deref(),
        Some("dev signing: 2 codesigning identities found; set ACACIA_DEV_SIGN_IDENTITY to pick one (skipping)")
    );
    assert_eq!(ambiguous_identity_warning(None, &[]), None);
    assert_eq!(ambiguous_identity_warning(None, &one), None);
    assert_eq!(ambiguous_identity_warning(Some("-"), &two), None);
    assert_eq!(
        ambiguous_identity_warning(Some("Apple Development: Acacia"), &two),
        None
    );
}

fn tool_plan(app: &Path, native: &[PathBuf]) -> Vec<(PathBuf, String)> {
    let helper = app.join("Contents/Library/Helpers/Acacia Editor.app");
    let mut plan: Vec<(PathBuf, String)> = native
        .iter()
        .map(|lib| {
            let name = lib.file_name().unwrap().to_string_lossy();
            (lib.clone(), format!("dev.acacia.native.{name}"))
        })
        .collect();
    plan.extend(
        [
            (helper.join("Contents/MacOS/acacia-play-child"), "dev.acacia.play-child"),
            (helper, "dev.acacia.editor"),
            (app.join("Contents/MacOS/acacia"), "dev.acacia.cli"),
            (
                app.join("Contents/MacOS/acacia-import-worker"),
                "dev.acacia.import-worker",
            ),
            (app.to_path_buf(), "dev.acacia"),
        ]
        .map(|(path, identifier)| (path, identifier.to_owned())),
    );
    plan
}

#[test]
fn an_installed_app_is_signed_inside_out_with_the_dev_identifiers() {
    let app = Path::new("/slot/payload");
    assert_eq!(dev_app_signing_plan(app), tool_plan(app, &[]));
}

#[test]
fn the_native_libraries_of_an_installed_app_are_signed_before_everything_that_loads_them() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path();
    let frameworks = app.join("Contents/Frameworks");
    std::fs::create_dir_all(frameworks.join("nested")).unwrap();
    for name in ["libswscale.9.dylib", "libavcodec.62.dylib"] {
        std::fs::write(frameworks.join(name), b"").unwrap();
    }
    assert_eq!(
        dev_app_signing_plan(app),
        tool_plan(
            app,
            &[
                frameworks.join("libavcodec.62.dylib"),
                frameworks.join("libswscale.9.dylib")
            ]
        )
    );
}

#[test]
fn seal_app_fails_when_signing_is_unavailable_or_app_is_missing() {
    let temp = tempfile::tempdir().unwrap();
    let signer = DevSigner::new(temp.path(), "-".to_owned()).unwrap();
    assert!(signer.seal_app(&temp.path().join("missing.app")).is_err());
}
