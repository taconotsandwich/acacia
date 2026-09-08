#[test]
fn web_worklet_bundle_requires_cross_origin_isolation() {
    let (_dir, bundle_dir) = bundle_web_project(true);

    let headers = std::fs::read_to_string(bundle_dir.join("_headers")).unwrap();
    assert_eq!(
        headers,
        "/*\n  Cross-Origin-Opener-Policy: same-origin\n  Cross-Origin-Embedder-Policy: require-corp\n"
    );

    let html = std::fs::read_to_string(bundle_dir.join("index.html")).unwrap();
    let guard = html
        .find("if (!globalThis.crossOriginIsolated)")
        .expect("worklet boot checks cross-origin isolation");
    let import = html
        .find("await import(")
        .expect("isolated worklet boot imports main.js");
    assert!(guard < import);
    assert!(html.contains("Cross-Origin-Opener-Policy: same-origin"));
    assert!(html.contains("Cross-Origin-Embedder-Policy: require-corp"));
    assert!(html.contains("replaceWith(message)"));

    let manifest: WebAssetManifest =
        serde_json::from_slice(&std::fs::read(bundle_dir.join("asset-manifest.json")).unwrap())
            .unwrap();
    assert!(manifest.files.iter().any(|entry| entry.path == "_headers"));
}

#[test]
fn default_web_bundle_omits_worklet_isolation_files_and_guard() {
    let (_dir, bundle_dir) = bundle_web_project(false);

    assert!(!bundle_dir.join("_headers").exists());
    let html = std::fs::read_to_string(bundle_dir.join("index.html")).unwrap();
    assert!(!html.contains("crossOriginIsolated"));
    assert!(!html.contains("Cross-Origin-Opener-Policy"));
    assert!(!html.contains("Cross-Origin-Embedder-Policy"));
    assert!(html.contains(r#"<script type="module" src="./main.js?v="#));
}

fn bundle_web_project(audio_web_worklet: bool) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path().join("project");
    std::fs::create_dir_all(&project_dir).unwrap();
    std::fs::write(
        project_dir.join("acacia.toml"),
        format!(
            r#"
[project]
name = "web-worklet"

[engine]
version = "0.1.0"

[engine.packages]
enabled = []

[build.features]
audio_web_worklet = {audio_web_worklet}
"#
        ),
    )
    .unwrap();

    let ctx = BuildContext::new(&project_dir, BuildProfile::Dev, TargetPlatform::Web).unwrap();
    let bundle_dir = dir.path().join("bundle");
    super::web_bundle::bundle_web(&ctx, &dir.path().join("linked"), &bundle_dir, "web-worklet")
        .unwrap();
    (dir, bundle_dir)
}
