#[cfg(feature = "acacia-audio")]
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

#[cfg(feature = "acacia-audio")]
#[test]
fn explicitly_disabled_worklet_omits_isolation_files_and_guard() {
    let (_dir, bundle_dir) = bundle_web_project(false);

    assert!(!bundle_dir.join("_headers").exists());
    let html = std::fs::read_to_string(bundle_dir.join("index.html")).unwrap();
    assert!(!html.contains("crossOriginIsolated"));
    assert!(!html.contains("Cross-Origin-Opener-Policy"));
    assert!(!html.contains("Cross-Origin-Embedder-Policy"));
    assert!(html.contains(r#"<script type="module" src="./main.js?v="#));
}

#[cfg(feature = "acacia-audio")]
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
enabled = ["acacia-audio"]

[build.features]
audio_web_worklet = {audio_web_worklet}
"#
        ),
    )
    .unwrap();

    let ctx = BuildContext::new(
        &project_dir,
        BuildProfile::Dev,
        TargetPlatform::Web,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let bundle_dir = dir.path().join("bundle");
    super::web_bundle::bundle_web(&ctx, &dir.path().join("linked"), &bundle_dir, "web-worklet")
        .unwrap();
    (dir, bundle_dir)
}

#[cfg(feature = "acacia-audio")]
#[test]
fn default_audio_web_builds_configure_worklets_in_both_profiles() {
    use super::release_profile::{apply_runtime_build_config, runtime_build_config};
    for profile in [BuildProfile::Dev, BuildProfile::Release] {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("acacia.toml"),
            r#"
[project]
name = "web-audio"
[engine]
version = "0.1.0"
[engine.packages]
enabled = ["acacia-audio"]
"#,
        )
        .unwrap();
        let mut ctx = BuildContext::new(dir.path(), profile, TargetPlatform::Web, RuntimeRole::Client, None).unwrap();
        assert!(ctx.uses_audio_worklet());
        let config = runtime_build_config(&ctx);
        assert!(config.build_std);
        assert_eq!(config.toolchain.as_deref(), Some("nightly"));
        let mut command = std::process::Command::new("cargo");
        apply_runtime_build_config(&ctx, &mut command);
        let env: std::collections::HashMap<_, _> = command
            .get_envs()
            .filter_map(|(key, value)| {
                value.map(|value| {
                    (
                        key.to_string_lossy().into_owned(),
                        value.to_string_lossy().into_owned(),
                    )
                })
            })
            .collect();
        assert_eq!(
            env.get("RUSTUP_TOOLCHAIN").map(String::as_str),
            Some("nightly")
        );
        assert_eq!(
            env.get("CARGO_UNSTABLE_BUILD_STD").map(String::as_str),
            Some("std,panic_abort")
        );
        assert!(env["CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS"].contains("--shared-memory"));
        assert!(env["CFLAGS_wasm32-unknown-unknown"].contains("-matomics"));
        let bundle = dir.path().join("bundle");
        super::web_bundle::bundle_web(&ctx, &dir.path().join("linked"), &bundle, "web-audio")
            .unwrap();
        assert!(bundle.join("_headers").exists());
        ctx.target = TargetPlatform::MacOS;
        assert!(!ctx.uses_audio_worklet());
        assert!(!runtime_build_config(&ctx).build_std);
    }
}

#[test]
fn web_without_audio_keeps_the_standard_toolchain_and_boot() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("acacia.toml"),
        r#"
[project]
name = "silent-web"
[engine]
version = "0.1.0"
[engine.packages]
enabled = []
"#,
    )
    .unwrap();
    let ctx = BuildContext::new(dir.path(), BuildProfile::Dev, TargetPlatform::Web, RuntimeRole::Client, None).unwrap();
    assert!(!ctx.uses_audio_worklet());
    assert!(super::release_profile::runtime_build_config(&ctx)
        .toolchain
        .is_none());
    let bundle = dir.path().join("bundle");
    super::web_bundle::bundle_web(&ctx, &dir.path().join("linked"), &bundle, "silent-web").unwrap();
    assert!(!bundle.join("_headers").exists());
}
