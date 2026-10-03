use super::*;

#[test]
fn asio_host_resolves_sdk_bindings_outside_the_engine_workspace() {
    let directory = tempfile::tempdir().unwrap();
    let runtime = workspace_root().join("crates/acacia-runtime");
    let manifest = render_host_cargo_toml(
        &runtime,
        &[],
        &["acacia-audio".into(), "audio-asio".into()],
        &BuildReleaseSection::default(),
        BuildHostKind::Std,
        false,
        TargetPlatform::Windows,
    );
    std::fs::write(directory.path().join("Cargo.toml"), manifest).unwrap();
    std::fs::create_dir(directory.path().join("src")).unwrap();
    std::fs::write(directory.path().join("src/main.rs"), "fn main() {}\n").unwrap();
    copy_workspace_cargo_lock(directory.path()).unwrap();
    let output = std::process::Command::new("cargo")
        .args([
            "metadata",
            "--offline",
            "--format-version",
            "1",
            "--filter-platform",
            "x86_64-pc-windows-gnu",
        ])
        .current_dir(directory.path())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let metadata: cargo_metadata::Metadata = serde_json::from_slice(&output.stdout).unwrap();
    let bindings = metadata
        .packages
        .iter()
        .find(|package| package.name == "asio-sys")
        .expect("the ASIO host must include the SDK bindings");
    assert!(
        bindings
            .source
            .as_ref()
            .is_some_and(cargo_metadata::Source::is_crates_io),
        "audio-asio must resolve asio-sys from crates.io"
    );
    let resolved = metadata.resolve.unwrap();
    assert!(resolved.nodes.iter().any(|node| node.id == bindings.id));
}
