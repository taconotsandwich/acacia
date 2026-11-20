use crate::support;

use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::OnceLock;
use std::time::Duration;

use wait_timeout::ChildExt;

const BARE_TARGET: &str = "aarch64-unknown-none";
const LINKME_SECTION: &str = "linkme_SCRIPT_RECORD_BUILDERS";
const QEMU: &str = "qemu-system-aarch64";
const REQUIRE_QEMU_ENV: &str = "ACACIA_REQUIRE_QEMU";
const SCRIPT_NAME: &str = "acacia_boot_linkcheck::Ticker";
const INIT_FAILURE_STATUS: i32 = 64;
const QEMU_TIMEOUT: Duration = Duration::from_secs(60);

static QEMU_ELF: OnceLock<Result<Option<PathBuf>, String>> = OnceLock::new();

fn qemu_elf() -> Option<PathBuf> {
    match QEMU_ELF.get_or_init(build_qemu_elf) {
        Ok(image) => image.clone(),
        Err(error) => panic!("{error}"),
    }
}

fn build_qemu_elf() -> Result<Option<PathBuf>, String> {
    if cfg!(coverage) {
        eprintln!("skipping QEMU boot test: {BARE_TARGET} has no profiler runtime for coverage");
        return Ok(None);
    }
    if !qemu_is_available()? {
        return skip(format!("{QEMU} is not on PATH"));
    }
    if !target_is_installed()? {
        return skip(format!("rustup target {BARE_TARGET} is not installed"));
    }

    let _cargo_lock = support::lock_cargo();
    let linker_script = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("qemu/virt.ld")
        .canonicalize()
        .map_err(|error| format!("failed to resolve QEMU linker script: {error}"))?;
    let mut rustflags = env::var_os("RUSTFLAGS").unwrap_or_default();
    if !rustflags.is_empty() {
        rustflags.push(" ");
    }
    rustflags.push(format!(
        "-C link-arg=-T{} -C link-arg=-znostart-stop-gc",
        linker_script.display()
    ));

    let output = Command::new(cargo_command())
        .current_dir(support::workspace_root())
        .args([
            "build",
            "-p",
            "acacia-boot-linkcheck",
            "--bin",
            "acacia-runtime-qemu",
            "--features",
            "bare",
            "--no-default-features",
            "--target",
            BARE_TARGET,
            "--release",
            "-j8",
        ])
        .env("RUSTFLAGS", rustflags)
        .env("CARGO_PROFILE_RELEASE_STRIP", "none")
        .output()
        .map_err(|error| format!("failed to spawn QEMU cargo build: {error}"))?;
    if !output.status.success() {
        return Err(format_command_failure("QEMU cargo build", &output));
    }

    let elf = support::target_dir()
        .join(BARE_TARGET)
        .join("release")
        .join("acacia-runtime-qemu");
    if !elf.is_file() {
        return Err(format!("QEMU ELF was not produced at {}", elf.display()));
    }
    verify_linkme_section(&elf)?;
    Ok(Some(elf))
}

// A run that sets ACACIA_REQUIRE_QEMU=1 fails instead of passing untested.
fn skip(reason: String) -> Result<Option<PathBuf>, String> {
    match env::var_os(REQUIRE_QEMU_ENV) {
        Some(value) if value == "1" => Err(format!("{REQUIRE_QEMU_ENV}=1 but {reason}")),
        _ => {
            eprintln!("skipping QEMU boot test: {reason}");
            Ok(None)
        }
    }
}

fn qemu_is_available() -> Result<bool, String> {
    match Command::new(QEMU).arg("--version").output() {
        Ok(output) if output.status.success() => Ok(true),
        Ok(output) => Err(format_command_failure("QEMU version probe", &output)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(format!("failed to probe {QEMU}: {error}")),
    }
}

fn target_is_installed() -> Result<bool, String> {
    let output = Command::new("rustup")
        .args(["target", "list", "--installed"])
        .output()
        .map_err(|error| format!("failed to query installed rustup targets: {error}"))?;
    if !output.status.success() {
        return Err(format_command_failure("rustup target list", &output));
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .any(|target| target.trim() == BARE_TARGET))
}

fn cargo_command() -> OsString {
    env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"))
}

fn llvm_tool(name: &str) -> Option<PathBuf> {
    let output = Command::new("rustc")
        .args(["--print", "sysroot"])
        .output()
        .expect("rustc should report its active sysroot");
    if !output.status.success() {
        return None;
    }
    let rustlib = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim())
        .join("lib")
        .join("rustlib");
    for entry in fs::read_dir(rustlib).ok()?.flatten() {
        let tool = entry.path().join("bin").join(name);
        if tool.is_file() {
            return Some(tool);
        }
    }
    None
}

fn verify_linkme_section(elf: &Path) -> Result<(), String> {
    if let Some(readelf) = llvm_tool("llvm-readelf") {
        let output = Command::new(&readelf)
            .args(["-S", "-W"])
            .arg(elf)
            .output()
            .map_err(|error| format!("failed to run {}: {error}", readelf.display()))?;
        if !output.status.success() {
            return Err(format_command_failure("llvm-readelf", &output));
        }
        let headers = String::from_utf8_lossy(&output.stdout);
        let section = headers
            .lines()
            .find(|line| line.contains(LINKME_SECTION))
            .ok_or_else(|| format!("ELF has no {LINKME_SECTION} section:\n{headers}"))?;
        if section
            .split_whitespace()
            .any(|field| field == "0000000000000000")
        {
            return Err(format!("{LINKME_SECTION} must not be empty: {section}"));
        }
        return Ok(());
    }

    let readobj = llvm_tool("llvm-readobj")
        .ok_or_else(|| "active toolchain has neither llvm-readelf nor llvm-readobj".to_string())?;
    let output = Command::new(&readobj)
        .arg("--sections")
        .arg(elf)
        .output()
        .map_err(|error| format!("failed to run {}: {error}", readobj.display()))?;
    if !output.status.success() {
        return Err(format_command_failure("llvm-readobj", &output));
    }
    let sections = String::from_utf8_lossy(&output.stdout);
    let section = sections
        .split("Section {")
        .find(|section| section.contains(&format!("Name: {LINKME_SECTION}")))
        .ok_or_else(|| format!("ELF has no {LINKME_SECTION} section:\n{sections}"))?;
    if section.lines().any(|line| line.trim() == "Size: 0x0") {
        return Err(format!("{LINKME_SECTION} must not be empty: {section}"));
    }
    Ok(())
}

fn run_qemu(elf: &Path, image: &Path, image_len: usize) -> Result<Output, String> {
    let mut child = Command::new(QEMU)
        .args([
            "-M",
            "virt",
            "-cpu",
            "cortex-a57",
            "-m",
            "256M",
            "-display",
            "none",
            // The image uses no network. Without this the machine gets its
            // default NIC, whose option ROM not every QEMU install ships.
            "-nic",
            "none",
            "-semihosting",
            "-serial",
            "stdio",
            "-kernel",
        ])
        .arg(elf)
        .args([
            "-device",
            &format!(
                "loader,file={},addr=0x48000000,force-raw=on",
                image.display()
            ),
        ])
        .args([
            "-device",
            &format!("loader,addr=0x47fffff8,data={image_len},data-len=8"),
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("failed to spawn QEMU: {error}"))?;

    let status = match child.wait_timeout(QEMU_TIMEOUT) {
        Ok(Some(status)) => status,
        Ok(None) => {
            let _ = child.kill();
            let _ = child.wait();
            let (stdout, stderr) = read_child_pipes(&mut child);
            return Err(format!(
                "QEMU timed out after {}s\nstdout:\n{}\nstderr:\n{}",
                QEMU_TIMEOUT.as_secs(),
                String::from_utf8_lossy(&stdout),
                String::from_utf8_lossy(&stderr)
            ));
        }
        Err(error) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("failed while waiting for QEMU: {error}"));
        }
    };
    let (stdout, stderr) = read_child_pipes(&mut child);
    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

fn read_child_pipes(child: &mut std::process::Child) -> (Vec<u8>, Vec<u8>) {
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    if let Some(mut pipe) = child.stdout.take() {
        pipe.read_to_end(&mut stdout)
            .expect("QEMU stdout should remain readable");
    }
    if let Some(mut pipe) = child.stderr.take() {
        pipe.read_to_end(&mut stderr)
            .expect("QEMU stderr should remain readable");
    }
    (stdout, stderr)
}

fn fixture_image() -> Vec<u8> {
    acacia_boot::test_fixtures::scripted_content_image_with_u32_field(SCRIPT_NAME, "limit", 3)
}

fn run_fixture(image: &[u8]) -> Option<Output> {
    let elf = qemu_elf()?;
    let temp = tempfile::tempdir().expect("temporary QEMU directory should be created");
    let image_path = temp.path().join("content.image");
    fs::write(&image_path, image).expect("QEMU content image should be written");
    Some(run_qemu(&elf, &image_path, image.len()).unwrap_or_else(|error| panic!("{error}")))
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
fn qemu_runs_the_behavior_sequence_and_returns_its_exit_code() {
    let Some(output) = run_fixture(&fixture_image()) else {
        return;
    };
    assert_eq!(
        output.status.code(),
        Some(acacia_boot_linkcheck::BEHAVIOR_EXIT_CODE),
        "QEMU should finish every behavior wait and mutation:\n{}",
        format_command_failure("QEMU boot", &output)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("acacia-qemu: booted"),
        "QEMU serial output should contain the boot marker: {stdout}"
    );
}

#[test]
fn qemu_reports_bad_image_magic() {
    let mut image = fixture_image();
    image[0] ^= 0xff;
    let Some(output) = run_fixture(&image) else {
        return;
    };
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(INIT_FAILURE_STATUS),
        "bad image serial output: {stdout}\nstderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        stdout.contains("acacia-qemu: init failed"),
        "bad image serial output should contain the init failure line: {stdout}"
    );
}
