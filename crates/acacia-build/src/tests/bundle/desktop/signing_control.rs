use super::*;
use crate::bundle_test_paths::{bundle_paths, linked_paths, project_manifest, write_linked_executable};
use crate::platform::TargetPlatform;
use acacia_process_supervisor::ProcessRunErrorKind;
use std::{
    os::unix::fs::PermissionsExt,
    process::Command,
    time::{Duration, Instant},
};

#[test]
fn macos_bundle_cancellation_stops_before_reading_inputs() {
    let directory = tempfile::tempdir().unwrap();
    let output = directory.path().join("not-created");
    let paths = bundle_paths(directory.path(), TargetPlatform::MacOS, "Canceled", &output);
    let error = bundle_macos(&paths, &project_manifest(directory.path()), None, None, None, &|| true).unwrap_err();
    let crate::BuildError::Process(error) = error else {
        panic!("bundle cancellation was lost");
    };
    assert_eq!(error.kind, ProcessRunErrorKind::Canceled);
    assert!(error.cleanup_complete);
    assert!(!output.exists());
}

#[test]
fn a_configured_signing_identity_is_used_without_a_keychain_lookup() {
    // The lookup is canceled, so only a configured identity can succeed.
    let identity = |configured| crate::bundle::desktop::macos::macos_signing_identity(configured, None, &|| true);
    assert_eq!(identity(Some(" Developer ID ")).unwrap(), "Developer ID");
    for unset in [None, Some(""), Some("  ")] {
        let Err(crate::BuildError::Process(error)) = identity(unset) else {
            panic!("{unset:?} skipped the keychain lookup");
        };
        assert_eq!(error.kind, ProcessRunErrorKind::Canceled);
    }
}

#[test]
fn stalled_signing_tools_preserve_the_previous_bundle_and_leave_no_descendants() {
    let helper = format!(
        "{}::signing_control_child",
        module_path!().strip_prefix("acacia_build::").unwrap()
    );
    for tool in ["security", "codesign"] {
        let directory = tempfile::tempdir().unwrap();
        let mut paths = vec![directory.path().join("tools")];
        paths.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap()));
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args(["--ignored", "--exact", &helper, "--nocapture"])
            .env("ACACIA_SIGNING_CONTROL_TOOL", tool)
            .env("ACACIA_SIGNING_CONTROL_DIR", directory.path())
            .env("PATH", std::env::join_paths(paths).unwrap());
        let output = acacia_process_supervisor::run_captured(
            &mut command,
            "qualify contained signing tool",
            Some(Instant::now() + Duration::from_secs(20)),
            &|| false,
        )
        .unwrap();
        assert!(
            output.status.success(),
            "{tool}: {}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
#[ignore = "isolated environment for the signing containment qualification"]
fn signing_control_child() {
    let Ok(tool) = std::env::var("ACACIA_SIGNING_CONTROL_TOOL") else {
        return;
    };
    // The parent owns this directory and put its tools folder first on PATH.
    let directory = std::path::PathBuf::from(std::env::var_os("ACACIA_SIGNING_CONTROL_DIR").unwrap());
    write_bundle_manifest(&directory, "");
    let output = directory.join("bundle");
    let paths = linked_paths(&directory, TargetPlatform::MacOS, "TestGame", &output);
    // Enough to enter the signing path; the isolated fake signer never parses it.
    write_linked_executable(&paths, [0xCF, 0xFA, 0xED, 0xFE]);
    let tools = directory.join("tools");
    std::fs::create_dir(&tools).unwrap();
    let binary = tools.join(&tool);
    let running = directory.join("tool-running");
    std::fs::write(
        &binary,
        format!(
            "#!/bin/sh\nprintf 'tool entered'\nsleep 30 &\n: > '{}'\nwait\n",
            running.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o755)).unwrap();
    let previous = output.join("TestGame.app/previous.txt");
    std::fs::create_dir_all(previous.parent().unwrap()).unwrap();
    std::fs::write(&previous, "last good bundle").unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    let error = bundle_macos(
        &paths,
        &project_manifest(&directory),
        None,
        // An identity skips the keychain lookup, so the stalled tool is codesign.
        (tool == "codesign").then_some("-"),
        Some(deadline),
        &|| {
            // The first exec of a new script can stall past the deadline under
            // load. Hold a due deadline until the tool has printed and started its
            // background child, so the deadline always stops a running tree.
            while Instant::now() >= deadline && !running.exists() && Instant::now() < deadline + Duration::from_secs(10)
            {
                std::thread::sleep(Duration::from_millis(5));
            }
            false
        },
    )
    .unwrap_err();
    let crate::BuildError::Process(error) = error else {
        panic!("signing tool failure lost its process details: {error}");
    };
    assert_eq!(error.kind, ProcessRunErrorKind::Deadline);
    assert!(error.cleanup_complete, "{error}");
    assert_eq!(error.stdout, b"tool entered");
    assert_eq!(std::fs::read_to_string(previous).unwrap(), "last good bundle");
    let entries = std::fs::read_dir(&output)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect::<Vec<_>>();
    assert_eq!(entries, [std::ffi::OsString::from("TestGame.app")]);
}
