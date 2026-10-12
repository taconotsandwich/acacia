use crate::support;

use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::OnceLock;

const BARE_TARGET: &str = "aarch64-unknown-none";
const LINKME_SECTION: &str = "linkme_SCRIPT_RECORD_BUILDERS";

static BARE_IMAGE: OnceLock<Result<Option<PathBuf>, String>> = OnceLock::new();

fn bare_image() -> Option<PathBuf> {
    match BARE_IMAGE.get_or_init(build_bare_image) {
        Ok(image) => image.clone(),
        Err(error) => panic!("{error}"),
    }
}

fn build_bare_image() -> Result<Option<PathBuf>, String> {
    if !target_is_installed()? {
        eprintln!("skipping bare linkcheck: rustup target {BARE_TARGET} is not installed");
        return Ok(None);
    }

    let _cargo_lock = support::lock_cargo();
    let mut rustflags = env::var_os("RUSTFLAGS").unwrap_or_default();
    if !rustflags.is_empty() {
        rustflags.push(" ");
    }
    rustflags.push("-C link-arg=-znostart-stop-gc");

    let output = Command::new(cargo_command())
        .current_dir(support::workspace_root())
        .args([
            "build",
            "-p",
            "acacia-boot-linkcheck",
            "--bin",
            "acacia-runtime-linkcheck",
            "--features",
            "bare",
            "--no-default-features",
            "--target",
            BARE_TARGET,
            "--release",
            "-j4",
        ])
        .env("RUSTFLAGS", rustflags)
        .env("CARGO_PROFILE_RELEASE_STRIP", "none")
        .output()
        .map_err(|error| format!("failed to spawn bare cargo build: {error}"))?;
    if !output.status.success() {
        return Err(format_command_failure("bare cargo build", &output));
    }

    let image = support::target_dir()
        .join(BARE_TARGET)
        .join("release")
        .join("acacia-runtime-linkcheck");
    if !image.is_file() {
        return Err(format!("bare ELF was not produced at {}", image.display()));
    }
    Ok(Some(image))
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
    assert!(
        output.status.success(),
        "rustc --print sysroot failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let sysroot = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
    let rustlib = sysroot.join("lib").join("rustlib");
    let entries = fs::read_dir(&rustlib).ok()?;
    for entry in entries.flatten() {
        let tool = entry.path().join("bin").join(name);
        if tool.is_file() {
            return Some(tool);
        }
        let tool_exe = entry.path().join("bin").join(format!("{name}.exe"));
        if tool_exe.is_file() {
            return Some(tool_exe);
        }
    }
    None
}

fn run_tool(tool: &Path, args: &[&str], image: &Path) -> Output {
    let mut command = Command::new(tool);
    command.args(args).arg(image);
    let output = command.output().expect("LLVM inspection tool should run");
    assert!(
        output.status.success(),
        "{} failed:\n{}",
        tool.display(),
        String::from_utf8_lossy(&output.stderr)
    );
    output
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
#[cfg_attr(
    coverage,
    ignore = "the bare no_std target has no profiler runtime for coverage instrumentation"
)]
fn bare_image_links_with_rust_lld() {
    let Some(image) = bare_image() else {
        return;
    };
    assert!(
        image.is_file(),
        "bare ELF should exist at {}",
        image.display()
    );
}

#[test]
#[cfg_attr(
    coverage,
    ignore = "the bare no_std target has no profiler runtime for coverage instrumentation"
)]
fn bare_image_keeps_linkme_section() {
    let Some(image) = bare_image() else {
        return;
    };
    let Some(readelf) = llvm_tool("llvm-readelf") else {
        eprintln!("skipping linkme section inspection: active toolchain has no llvm-readelf");
        return;
    };
    let output = run_tool(&readelf, &["-S", "-W"], &image);
    let headers = String::from_utf8_lossy(&output.stdout);
    let section = headers
        .lines()
        .find(|line| line.contains(LINKME_SECTION))
        .unwrap_or_else(|| panic!("ELF has no {LINKME_SECTION} section:\n{headers}"));
    let fields = section.split_whitespace().collect::<Vec<_>>();
    let name_index = fields
        .iter()
        .position(|field| *field == LINKME_SECTION)
        .expect("matching section line should contain the exact section name");
    let size = fields
        .get(name_index + 4)
        .and_then(|size| u64::from_str_radix(size, 16).ok())
        .expect("readelf should report a hexadecimal section size");
    assert_ne!(size, 0, "{LINKME_SECTION} must not be empty");
}

#[test]
#[cfg_attr(
    coverage,
    ignore = "the bare no_std target has no profiler runtime for coverage instrumentation"
)]
fn bare_image_exports_host_entry_points() {
    let Some(image) = bare_image() else {
        return;
    };
    let Some(nm) = llvm_tool("llvm-nm") else {
        eprintln!("skipping entry-point inspection: active toolchain has no llvm-nm");
        return;
    };
    let output = run_tool(&nm, &["--defined-only"], &image);
    let symbols = String::from_utf8_lossy(&output.stdout);
    for symbol in [
        "acacia_host_init",
        "acacia_host_tick",
        "acacia_host_shutdown",
        "acacia_host_exit_code",
    ] {
        assert!(
            symbols.lines().any(|line| line.ends_with(symbol)),
            "ELF does not define {symbol}:\n{symbols}"
        );
    }
}

#[test]
#[cfg_attr(
    coverage,
    ignore = "the bare no_std target has no profiler runtime for coverage instrumentation"
)]
fn bare_image_has_no_undefined_symbols() {
    let Some(image) = bare_image() else {
        return;
    };
    let Some(nm) = llvm_tool("llvm-nm") else {
        eprintln!("skipping undefined-symbol inspection: active toolchain has no llvm-nm");
        return;
    };
    let output = run_tool(&nm, &["-u"], &image);
    let undefined = String::from_utf8_lossy(&output.stdout);
    assert!(
        undefined.trim().is_empty(),
        "bare ELF has undefined symbols:\n{undefined}"
    );
}
