struct HeadedBundleFixture(PathBuf);

impl HeadedBundleFixture {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("acacia-headed-bundle-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        Self(root)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for HeadedBundleFixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn write_headed_bundle_fixture(
    root: &Path,
    editor_app_enabled: &[&str],
    launcher_app_enabled: &[&str],
    dev_bundle_features: &str,
    justfile_bundle_line: &str,
) {
    let write = |rel: &str, content: &str| {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    };
    let format_list = |items: &[&str]| {
        items
            .iter()
            .map(|item| format!("\"{item}\""))
            .collect::<Vec<_>>()
            .join(", ")
    };
    write(
        "crates/acacia-editor-app/acacia.toml",
        &format!(
            "[project]\nname = \"acacia-editor\"\nversion = \"0.1.0\"\nkind = \"tool\"\n\n\
             [engine]\nversion = \"0.1.0\"\n\n[engine.packages]\nenabled = [{}]\n",
            format_list(editor_app_enabled)
        ),
    );
    write(
        "crates/acacia-launcher-app/acacia.toml",
        &format!(
            "[project]\nname = \"acacia-launcher\"\nversion = \"0.1.0\"\nkind = \"tool\"\n\n\
             [engine]\nversion = \"0.1.0\"\n\n[engine.packages]\nenabled = [{}]\n",
            format_list(launcher_app_enabled)
        ),
    );
    write("crates/acacia-dev-bundle/Cargo.toml", dev_bundle_features);
    write(
        "justfile",
        &format!("bundle *args:\n    #!/bin/sh\n    {justfile_bundle_line}\n"),
    );
}

#[test]
fn headed_bundle_contract_is_clean_for_workspace() {
    let root = workspace_root();
    let report = super::contracts::headed_bundle_contract_report(&root).unwrap();
    assert!(
        report.mismatches.is_empty(),
        "headed bundle contract mismatches:\n{}",
        report.mismatches.join("\n")
    );
    let sync = super::contracts::dev_bundle_sync_report(&root, false).unwrap();
    assert!(!sync.updated);
    assert!(
        sync.mismatches.is_empty(),
        "dev-bundle sync mismatches:\n{}",
        sync.mismatches.join("\n")
    );
}

#[test]
fn headed_bundle_contract_rejects_tool_app_package_outside_editor_closure() {
    let temp = HeadedBundleFixture::new("closure");
    let dev_bundle = std::fs::read_to_string(workspace_root().join("crates/acacia-dev-bundle/Cargo.toml")).unwrap();
    write_headed_bundle_fixture(
        temp.path(),
        &["acacia-ui", "acacia-script-rs", "acacia-audio", "acacia-platform-linux"],
        &["acacia-ui", "acacia-script-rs", "acacia-platform-macos"],
        &dev_bundle,
        "exec cargo run --quiet -p acacia-dev-bundle --locked --features headed -- \"$@\"",
    );

    let report = super::contracts::headed_bundle_contract_report(temp.path()).unwrap();
    assert!(
        report
            .mismatches
            .iter()
            .any(|msg| msg.contains("crates/acacia-editor-app/acacia.toml")
                && msg.contains("acacia-audio")
                && msg.contains("acacia-editor")),
        "expected missing closure package mismatch, got {:?}",
        report.mismatches
    );
}

#[test]
fn headed_bundle_contract_rejects_stale_dev_bundle_headed_feature() {
    let temp = HeadedBundleFixture::new("stale-manifest");
    let stale_manifest = format!(
        "[package]\nname = \"acacia-dev-bundle\"\n[features]\n\
         {GENERATED_FEATURE_SECTION_MARKER}\ndefault = []\n\
         headed = [\"acacia-build/acacia-core\", \"acacia-build/acacia-ui\"]\n"
    );
    write_headed_bundle_fixture(
        temp.path(),
        &["acacia-ui", "acacia-script-rs", "acacia-platform-linux"],
        &["acacia-ui", "acacia-script-rs", "acacia-platform-macos"],
        &stale_manifest,
        "exec cargo run --quiet -p acacia-dev-bundle --locked --features headed -- \"$@\"",
    );

    let report = super::contracts::headed_bundle_contract_report(temp.path()).unwrap();
    assert!(
        report
            .mismatches
            .iter()
            .any(|msg| msg.contains("headed") && msg.contains("acacia-build/scripting-rs")),
        "expected missing scripting-rs forward mismatch, got {:?}",
        report.mismatches
    );
}

#[test]
fn headed_bundle_contract_rejects_wrong_justfile_features() {
    let temp = HeadedBundleFixture::new("wrong-justfile");
    let dev_bundle = std::fs::read_to_string(workspace_root().join("crates/acacia-dev-bundle/Cargo.toml")).unwrap();
    write_headed_bundle_fixture(
        temp.path(),
        &["acacia-ui", "acacia-script-rs", "acacia-platform-linux"],
        &["acacia-ui", "acacia-script-rs", "acacia-platform-macos"],
        &dev_bundle,
        "exec cargo run --quiet -p acacia-dev-bundle --locked --features acacia-ui,scripting-rs -- \"$@\"",
    );

    let report = super::contracts::headed_bundle_contract_report(temp.path()).unwrap();
    assert!(
        report
            .mismatches
            .iter()
            .any(|msg| msg.contains("bundle") && msg.contains("acacia-ui,scripting-rs") && msg.contains("headed")),
        "expected justfile --features mismatch, got {:?}",
        report.mismatches
    );
}
