use super::*;

#[test]
fn required_variables_are_nonempty_and_media_paths_exist() {
    for value in [None, Some(OsString::new())] {
        assert!(
            check_env("HOST", false, value)
                .unwrap_err()
                .contains("unset or empty")
        );
    }
    assert!(check_env("HOST", false, Some("host".into())).is_ok());
    let dir = tempfile::tempdir().unwrap();
    assert!(check_env("MEDIA", true, Some(dir.path().as_os_str().to_owned())).is_ok());
    assert!(
        check_env(
            "MEDIA",
            true,
            Some(dir.path().join("missing").into_os_string())
        )
        .unwrap_err()
        .contains("path does not exist")
    );
}

#[test]
fn failed_environment_probes_use_the_toolchain_diagnostics() {
    let root = acacia_dev_support::workspace_root().unwrap();
    let pins = ToolchainPins::load(&root).unwrap();
    let output = probe(
        &root,
        command(root.join("nonexistent-tool"), &["--version"]),
    );
    let error = check_dotnet(pins.dotnet, output).unwrap_err();
    assert!(error.contains("could not run"));
    assert!(error.contains("global.json"));
    assert!(fix("dotnet", &pins).contains(&pins.dotnet.to_string()));
}

#[test]
fn missing_non_rust_tools_point_at_vendor_tools() {
    let root = acacia_dev_support::workspace_root().unwrap();
    let pins = ToolchainPins::load(&root).unwrap();
    for need in ["dotnet", "chrome-for-testing", "node"] {
        assert!(
            fix(need, &pins).starts_with("run `just vendor tools`"),
            "{need}"
        );
    }
    assert!(fix("cargo-nextest", &pins).starts_with("cargo install"));
}

#[test]
fn standalone_cargo_tools_are_known_needs_with_pinned_install_hints() {
    let pins = ToolchainPins::load(&acacia_dev_support::workspace_root().unwrap()).unwrap();
    for (tool, pin) in [("sccache", &PINS.sccache), ("mdbook", &PINS.mdbook)] {
        validate(&[tool.to_owned()]).unwrap();
        assert_eq!(
            fix(tool, &pins),
            format!("cargo install --locked {tool} --version {pin}")
        );
    }
}

#[test]
fn the_environment_subcommand_rejects_unknown_needs() {
    assert!(
        crate::run(vec!["check".into(), "environment".into(), "unknown".into()])
            .unwrap_err()
            .contains("unknown need")
    );
}
