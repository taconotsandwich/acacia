use crate::support;

use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::OnceLock;

const SCRIPT_NAME: &str = "acacia_boot_linkcheck::Ticker";

static DESKTOP_PROBE: OnceLock<Result<PathBuf, String>> = OnceLock::new();

fn desktop_probe() -> PathBuf {
    match DESKTOP_PROBE.get_or_init(build_desktop_probe) {
        Ok(probe) => probe.clone(),
        Err(error) => panic!("{error}"),
    }
}

fn build_desktop_probe() -> Result<PathBuf, String> {
    let _cargo_lock = support::lock_cargo();
    let output = Command::new(cargo_command())
        .current_dir(support::workspace_root())
        // An inherited CARGO_BUILD_TARGET would move the probe out of host-default target/release/.
        .env_remove("CARGO_BUILD_TARGET")
        .args([
            "build",
            "-p",
            "acacia-boot-linkcheck",
            "--bin",
            "acacia-runtime-desktop-probe",
            "--features",
            "desktop",
            "--no-default-features",
            "--release",
            "-j4",
        ])
        .env("CARGO_PROFILE_RELEASE_PANIC", "abort")
        .output()
        .map_err(|error| format!("failed to spawn desktop probe cargo build: {error}"))?;
    if !output.status.success() {
        return Err(format_command_failure("desktop probe cargo build", &output));
    }

    let probe = support::target_dir()
        .join("release")
        .join(format!("acacia-runtime-desktop-probe{}", env::consts::EXE_SUFFIX));
    if !probe.is_file() {
        return Err(format!("desktop probe was not produced at {}", probe.display()));
    }
    Ok(probe)
}

fn cargo_command() -> OsString {
    env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"))
}

fn run_probe(data_dir: &std::path::Path) -> Output {
    Command::new(desktop_probe())
        .args(["--ticks", "10"])
        .env("ACACIA_DATA_DIR", data_dir)
        .output()
        .expect("desktop probe should run")
}

fn format_command_failure(description: &str, output: &Output) -> String {
    format!(
        "{description} failed with {}\nstdout:\n{}\nstderr:\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

#[test]
fn desktop_probe_runs_the_behavior_sequence_and_returns_its_exit_code() {
    let data_dir = tempfile::tempdir().expect("temporary data directory should be created");
    let image = acacia_boot::test_fixtures::scripted_content_image_with_u32_field(SCRIPT_NAME, "limit", 3);
    fs::write(data_dir.path().join("content.image"), image).expect("content image should be written");

    let output = run_probe(data_dir.path());
    assert_eq!(
        output.status.code(),
        Some(acacia_boot_linkcheck::BEHAVIOR_EXIT_CODE),
        "desktop probe should finish every behavior wait and mutation:\n{}",
        format_command_failure("desktop probe", &output)
    );
}

#[test]
fn desktop_probe_loads_project_settings_from_linked_plugin_library() {
    let data_dir = tempfile::tempdir().expect("temporary data directory should be created");
    let image = acacia_boot::test_fixtures::scripted_content_image_with_u32_field_and_setting_i64(
        SCRIPT_NAME,
        "limit",
        1,
        "settings/project/linkcheck_settings.acaciadata",
        "exit_code",
        42,
    );
    fs::write(data_dir.path().join("content.image"), image).expect("content image should be written");

    let output = run_probe(data_dir.path());
    assert_eq!(
        output.status.code(),
        Some(42),
        "desktop probe should read linkcheck_settings from the linked plugin crate:\n{}",
        format_command_failure("desktop probe", &output)
    );
}

#[test]
fn desktop_probe_reports_missing_image() {
    let data_dir = tempfile::tempdir().expect("temporary data directory should be created");
    let output = run_probe(data_dir.path());
    assert_eq!(
        output.status.code(),
        Some(66),
        "missing image stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn desktop_probe_reports_bad_image_magic() {
    let data_dir = tempfile::tempdir().expect("temporary data directory should be created");
    fs::write(data_dir.path().join("content.image"), b"not an acacia image")
        .expect("corrupt content image should be written");

    let output = run_probe(data_dir.path());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(70), "bad image stderr: {stderr}");
    assert!(
        stderr.contains("content image error") && stderr.contains("magic"),
        "bad image stderr should describe the image failure: {stderr}"
    );
}
