use super::*;

#[test]
fn cargo_configured_build_flags_survive_remapping() {
    let temp = tempfile::tempdir().unwrap();
    std::fs::create_dir(temp.path().join("src")).unwrap();
    std::fs::create_dir(temp.path().join(".cargo")).unwrap();
    std::fs::write(
        temp.path().join("Cargo.toml"),
        "[package]\nname=\"release-flags-probe\"\nversion=\"0.0.0\"\nedition=\"2021\"\n[workspace]\n",
    )
    .unwrap();
    std::fs::write(
        temp.path().join(".cargo/config.toml"),
        "[build]\nrustflags=[\"--cfg\",\"project_flag\"]\n",
    )
    .unwrap();
    std::fs::write(
        temp.path().join("src/lib.rs"),
        "#![allow(unexpected_cfgs)]\n#[cfg(not(project_flag))]\ncompile_error!(\"configured build flags lost\");\n",
    )
    .unwrap();
    let rustc = Command::new("rustc").arg("-vV").output().unwrap();
    assert!(rustc.status.success());
    let version = String::from_utf8(rustc.stdout).unwrap();
    let triple = version.lines().find_map(|line| line.strip_prefix("host: ")).unwrap();
    let mut command = Command::new("cargo");
    command.args(["check", "--offline"]).current_dir(temp.path());
    command.env_remove("CARGO_ENCODED_RUSTFLAGS").env_remove("RUSTFLAGS");
    command.env_remove(format!(
        "CARGO_TARGET_{}_RUSTFLAGS",
        triple.to_uppercase().replace('-', "_")
    ));
    append(&mut command, triple, &["--remap-path-prefix=/unused=/project".into()]);
    let output = command.output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}

#[test]
fn remapping_preserves_encoded_flags_and_paths_with_spaces() {
    let mut command = Command::new("cargo");
    command.env("CARGO_ENCODED_RUSTFLAGS", "-C\x1fpanic=abort");
    append(
        &mut command,
        "x86_64-unknown-linux-gnu",
        &["--remap-path-prefix=/some path=/project".into()],
    );
    assert_eq!(
        resolved_command_env(&command, "CARGO_ENCODED_RUSTFLAGS").unwrap(),
        "-C\x1fpanic=abort\x1f--remap-path-prefix=/some path=/project"
    );
}

#[test]
fn target_flags_remain_target_scoped() {
    let mut command = Command::new("cargo");
    command.env_remove("CARGO_ENCODED_RUSTFLAGS").env_remove("RUSTFLAGS");
    command.env(
        "CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS",
        "-C target-feature=+atomics",
    );
    append(
        &mut command,
        "wasm32-unknown-unknown",
        &["--remap-path-prefix=/some path=/project".into()],
    );
    let config = command.get_args().last().unwrap().to_str().unwrap();
    let parsed: toml::Table = toml::from_str(config).unwrap();
    assert_eq!(
        parsed["target"]["wasm32-unknown-unknown"]["rustflags"]
            .as_array()
            .unwrap(),
        &vec![
            toml::Value::String("-C".into()),
            "target-feature=+atomics".into(),
            "--remap-path-prefix=/some path=/project".into()
        ]
    );
    assert!(resolved_command_env(&command, "CARGO_ENCODED_RUSTFLAGS").is_none());
}

#[cfg(unix)]
#[test]
fn a_root_behind_a_symlink_is_remapped_under_both_spellings() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let engine = root.join("engine");
    let link = root.join("linked");
    std::fs::create_dir(&engine).unwrap();
    std::os::unix::fs::symlink(&engine, &link).unwrap();
    assert_eq!(
        remap_flags(&[(link.clone(), "/engine"), (engine.clone(), "/project")]),
        [
            format!("--remap-path-prefix={}=/engine", link.display()),
            format!("--remap-path-prefix={}=/engine", engine.display()),
            format!("--remap-path-prefix={}=/project", engine.display()),
        ]
    );
}
