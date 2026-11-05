use acacia_process_supervisor::run_captured;
use std::{
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

use super::{
    ANDROID_RUST_TARGET, ProbeCommandOutput, ProbeIssue, ProbeSystem, WEB_RUST_TARGET,
    command_detail,
};
use crate::{
    bounded_file::read_bounded_nofollow_regular_file, bounded_wasm::validate_bounded_core_wasm,
};

const TARGET_PROBE_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_TARGET_ARTIFACT_BYTES: u64 = 32 * 1024 * 1024;
const RUST_METADATA_MAGIC: &[u8] = b"rust\0\0\0";
const MIN_RUST_METADATA_BYTES: usize = 64;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::contract::execution::probes) struct RustTargetCompileOutput {
    pub(super) command: ProbeCommandOutput,
    pub(super) artifact: Vec<u8>,
}

pub(super) fn compile_host_rust_target(
    rustc: &Path,
    target: &str,
) -> io::Result<RustTargetCompileOutput> {
    let workspace = tempfile::Builder::new()
        .prefix("acacia-rust-target-probe-")
        .tempdir()?;
    let (source, artifact, arguments) = compile_inputs(workspace.path(), target)?;
    fs::write(&source, source_text(target)?)?;

    let mut command = Command::new(rustc);
    command
        .args(arguments)
        .current_dir(workspace.path())
        .stdin(Stdio::null());
    super::host_environment::prepare_host_tool_command(&mut command)?;
    let output = run_captured(
        &mut command,
        &format!("Rust target `{target}` compile probe"),
        Some(std::time::Instant::now() + TARGET_PROBE_TIMEOUT),
        &|| false,
    )
    .map_err(|error| error.to_string())
    .map_err(bounded_process_error);

    let result = match output {
        Ok(output) if output.status.success() => {
            read_bounded_regular_file(&artifact).map(|artifact| RustTargetCompileOutput {
                command: ProbeCommandOutput {
                    success: true,
                    stdout: output.stdout,
                    stderr: output.stderr,
                },
                artifact,
            })
        }
        Ok(output) => Ok(RustTargetCompileOutput {
            command: ProbeCommandOutput {
                success: false,
                stdout: output.stdout,
                stderr: output.stderr,
            },
            artifact: Vec::new(),
        }),
        Err(error) => Err(error),
    };

    let cleanup = workspace.close();
    match (result, cleanup) {
        (Ok(output), Ok(())) => Ok(output),
        (Err(error), Ok(())) => Err(error),
        (Ok(_), Err(error)) => Err(io::Error::new(
            error.kind(),
            format!("remove Rust target probe workspace: {error}"),
        )),
        (Err(error), Err(cleanup_error)) => Err(io::Error::new(
            error.kind(),
            format!("{error}; remove Rust target probe workspace: {cleanup_error}"),
        )),
    }
}

pub(super) fn require_target_compilation(
    system: &impl ProbeSystem,
    rustc: &Path,
    target: &str,
) -> Result<(), ProbeIssue> {
    let output = system.compile_rust_target(rustc, target).map_err(|error| {
        ProbeIssue::failed(format!(
            "Rust target `{target}` compile probe could not execute `{}`: {error}",
            rustc.display()
        ))
    })?;
    if !output.command.success {
        return Err(ProbeIssue::failed(format!(
            "Rust target `{target}` could not compile a minimal crate with `{}`{}",
            rustc.display(),
            command_detail(&output.command)
        )));
    }

    match target {
        WEB_RUST_TARGET => validate_web_artifact(&output.artifact),
        ANDROID_RUST_TARGET => validate_android_metadata(&output.artifact),
        _ => Err(ProbeIssue::failed(format!(
            "Rust target `{target}` has no semantic compile-probe artifact validator"
        ))),
    }
}

fn compile_inputs(workspace: &Path, target: &str) -> io::Result<(PathBuf, PathBuf, Vec<OsString>)> {
    let source = workspace.join("probe.rs");
    let (artifact, crate_type, emit) = match target {
        WEB_RUST_TARGET => (workspace.join("probe.wasm"), "bin", "link"),
        ANDROID_RUST_TARGET => (workspace.join("probe.rmeta"), "lib", "metadata"),
        _ => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("unsupported Rust target probe `{target}`"),
            ));
        }
    };
    let arguments = vec![
        "--crate-name".into(),
        "acacia_target_probe".into(),
        "--edition".into(),
        "2021".into(),
        "--target".into(),
        target.into(),
        "--crate-type".into(),
        crate_type.into(),
        "--emit".into(),
        emit.into(),
        "-C".into(),
        "panic=abort".into(),
        "-o".into(),
        artifact.clone().into_os_string(),
        source.clone().into_os_string(),
    ];
    Ok((source, artifact, arguments))
}

fn source_text(target: &str) -> io::Result<&'static str> {
    match target {
        WEB_RUST_TARGET => Ok("fn main() { std::hint::black_box(0_u8); }\n"),
        ANDROID_RUST_TARGET => {
            Ok("pub fn acacia_target_probe() -> usize { std::mem::size_of::<usize>() }\n")
        }
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("unsupported Rust target probe `{target}`"),
        )),
    }
}

fn read_bounded_regular_file(path: &Path) -> io::Result<Vec<u8>> {
    let bytes = read_bounded_nofollow_regular_file(
        path,
        "Rust target probe artifact",
        MAX_TARGET_ARTIFACT_BYTES,
        None,
    )?;
    if bytes.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "Rust target probe artifact `{}` has invalid size 0 bytes",
                path.display(),
            ),
        ));
    }
    Ok(bytes)
}

fn validate_web_artifact(bytes: &[u8]) -> Result<(), ProbeIssue> {
    let module = validate_bounded_core_wasm(bytes).map_err(|error| {
        ProbeIssue::failed(format!(
            "Rust target `{WEB_RUST_TARGET}` compile probe emitted invalid WebAssembly: {error}"
        ))
    })?;
    if module.code_body_count() == 0 {
        return Err(ProbeIssue::failed(format!(
            "Rust target `{WEB_RUST_TARGET}` compile probe emitted no executable WebAssembly code"
        )));
    }
    Ok(())
}

fn validate_android_metadata(bytes: &[u8]) -> Result<(), ProbeIssue> {
    if !bytes.starts_with(RUST_METADATA_MAGIC) || bytes.len() < MIN_RUST_METADATA_BYTES {
        return Err(ProbeIssue::failed(format!(
            "Rust target `{ANDROID_RUST_TARGET}` compile probe emitted invalid Rust metadata"
        )));
    }
    Ok(())
}

fn bounded_process_error(error: String) -> io::Error {
    let kind = if error.contains("timed out") {
        io::ErrorKind::TimedOut
    } else {
        io::ErrorKind::Other
    };
    io::Error::new(kind, error)
}
