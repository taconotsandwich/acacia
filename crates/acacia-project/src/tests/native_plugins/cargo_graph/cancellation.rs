use super::*;
use acacia_process_supervisor::{ProcessRunErrorKind, run_captured};
use std::{
    os::unix::fs::PermissionsExt,
    path::Path,
    process::Command,
    time::{Duration, Instant},
};

fn manifest() -> ProjectManifest {
    ProjectManifest::from_toml("[project]\nname = \"controlled\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n[native_plugins]\ngame = { path = \"plugin\", importers = false }\n").unwrap()
}

#[test]
fn cancellation_is_checked_before_native_host_probe_or_project_resolution() {
    let missing = Path::new("/a-project-that-does-not-exist");
    let result = crate::native_plugins::resolve_native_plugins(missing, &manifest(), None, &|| true);
    let Err(NativePluginError::Process(error)) = result else {
        panic!("expected typed cancellation");
    };
    assert_eq!(error.kind, ProcessRunErrorKind::Canceled);
    assert!(error.cleanup_complete);
}

#[test]
fn pending_cargo_tree_is_canceled_or_times_out_with_complete_cleanup() {
    let directory = workspace("[dependencies]\nscript-api.workspace = true\n");
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let metadata = run_captured(
        Command::new(cargo)
            .args(["metadata", "--format-version", "1", "--no-deps"])
            .arg("--manifest-path")
            .arg(directory.path().join("plugin/Cargo.toml")),
        "prepare resolver fixture metadata",
        Some(Instant::now() + Duration::from_secs(20)),
        &|| false,
    )
    .unwrap();
    assert!(metadata.status.success());
    std::fs::write(directory.path().join("metadata.json"), metadata.stdout).unwrap();
    let tool = directory.path().join("cargo-fixture");
    std::fs::write(
        &tool,
        r#"#!/bin/sh
if [ "$1" = metadata ]; then cat "$ACACIA_RESOLVER_FIXTURE/metadata.json"; exit 0; fi
sleep 30 &
printf started > "$ACACIA_RESOLVER_FIXTURE/tree-started"
wait
"#,
    )
    .unwrap();
    std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
    for mode in ["cancel", "deadline"] {
        let marker = directory.path().join("tree-started");
        if marker.exists() {
            std::fs::remove_file(&marker).unwrap();
        }
        let output = run_captured(
            Command::new(std::env::current_exe().unwrap())
                .args([
                    "--ignored",
                    "--exact",
                    "native_plugins::cargo_graph::tests::cancellation::resolver_child",
                    "--nocapture",
                ])
                .env("CARGO", &tool)
                .env("ACACIA_RESOLVER_FIXTURE", directory.path())
                .env("ACACIA_RESOLVER_MODE", mode),
            "run isolated resolver fixture",
            Some(Instant::now() + Duration::from_secs(10)),
            &|| false,
        )
        .unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(marker.is_file());
    }
}

#[test]
#[ignore = "subprocess helper invoked by the resolver containment test"]
fn resolver_child() {
    let project = std::path::PathBuf::from(std::env::var_os("ACACIA_RESOLVER_FIXTURE").unwrap());
    let mode = std::env::var("ACACIA_RESOLVER_MODE").unwrap();
    let canceled = mode == "cancel";
    let deadline = Instant::now() + Duration::from_millis(if canceled { 5_000 } else { 500 });
    let result = resolve_native_plugins_for_target(
        &project,
        &manifest(),
        "x86_64-unknown-linux-gnu",
        RuntimeRole::Client,
        Some(deadline),
        &|| canceled && project.join("tree-started").exists(),
    );
    let Err(NativePluginError::Process(error)) = result else {
        panic!("expected a process failure");
    };
    assert_eq!(
        error.kind,
        if canceled {
            ProcessRunErrorKind::Canceled
        } else {
            ProcessRunErrorKind::Deadline
        }
    );
    assert!(error.cleanup_complete, "{error}");
}
