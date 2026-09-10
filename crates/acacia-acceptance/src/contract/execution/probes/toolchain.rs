use acacia_process_supervisor::run_captured;
use std::{
    ffi::OsString,
    io,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

use crate::executable_artifact::ExecutableFileIdentity;

mod host_environment;
mod target_compile;
mod web_linker;

pub(super) use target_compile::RustTargetCompileOutput;

pub(super) const ANDROID_RUST_TARGET: &str = "aarch64-linux-android";
pub(super) const WEB_RUST_TARGET: &str = "wasm32-unknown-unknown";
pub(super) const MAX_PROBE_DIRECTORY_ENTRIES: usize = 1_024;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct RustTargetProbe {
    pub(super) rustc: ExecutableFileIdentity,
    pub(super) cargo: ExecutableFileIdentity,
    pub(super) external_linker: Option<ExecutableFileIdentity>,
    pub(super) target_libdir: PathBuf,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum ProbeIssue {
    Unavailable(String),
    Failed(String),
}

impl ProbeIssue {
    pub(super) fn unavailable(reason: impl Into<String>) -> Self {
        Self::Unavailable(reason.into())
    }

    pub(super) fn failed(reason: impl Into<String>) -> Self {
        Self::Failed(reason.into())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct ProbeCommandOutput {
    pub(super) success: bool,
    pub(super) stdout: Vec<u8>,
    pub(super) stderr: Vec<u8>,
}

pub(super) trait ProbeSystem {
    fn host_os(&self) -> &str;
    fn host_arch(&self) -> &str;
    fn var_os(&self, name: &str) -> Option<OsString>;
    fn current_dir(&self) -> io::Result<PathBuf>;
    fn canonicalize(&self, path: &Path) -> io::Result<PathBuf>;
    fn is_dir(&self, path: &Path) -> bool;
    fn is_file(&self, path: &Path) -> bool;
    fn read_file(&self, path: &Path) -> io::Result<Vec<u8>>;
    fn executable_identity(&self, path: &Path) -> io::Result<ExecutableFileIdentity> {
        let canonical_path = self.canonicalize(path)?;
        let bytes = self.read_file(&canonical_path)?;
        ExecutableFileIdentity::from_observed_bytes(canonical_path, &bytes)
            .map_err(io::Error::other)
    }
    fn read_dir(&self, path: &Path) -> io::Result<Vec<PathBuf>>;
    fn run(&self, program: &Path, arguments: &[&str]) -> io::Result<ProbeCommandOutput>;
    fn compile_rust_target(
        &self,
        rustc: &Path,
        target: &str,
    ) -> io::Result<RustTargetCompileOutput>;
}

pub(super) struct HostProbeSystem;

impl ProbeSystem for HostProbeSystem {
    fn host_os(&self) -> &str {
        std::env::consts::OS
    }

    fn host_arch(&self) -> &str {
        std::env::consts::ARCH
    }

    fn var_os(&self, name: &str) -> Option<OsString> {
        std::env::var_os(name)
    }

    fn current_dir(&self) -> io::Result<PathBuf> {
        std::env::current_dir()
    }

    fn canonicalize(&self, path: &Path) -> io::Result<PathBuf> {
        path.canonicalize()
    }

    fn is_dir(&self, path: &Path) -> bool {
        path.is_dir()
    }

    fn is_file(&self, path: &Path) -> bool {
        path.is_file()
    }

    fn read_file(&self, path: &Path) -> io::Result<Vec<u8>> {
        std::fs::read(path)
    }

    fn executable_identity(&self, path: &Path) -> io::Result<ExecutableFileIdentity> {
        ExecutableFileIdentity::capture(path.to_path_buf()).map_err(io::Error::other)
    }

    fn read_dir(&self, path: &Path) -> io::Result<Vec<PathBuf>> {
        let mut entries = Vec::new();
        for entry in std::fs::read_dir(path)? {
            if entries.len() == MAX_PROBE_DIRECTORY_ENTRIES {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "probe directory `{}` exceeds the {MAX_PROBE_DIRECTORY_ENTRIES}-entry limit",
                        path.display()
                    ),
                ));
            }
            entries.push(entry?.path());
        }
        Ok(entries)
    }

    fn run(&self, program: &Path, arguments: &[&str]) -> io::Result<ProbeCommandOutput> {
        let mut command = Command::new(program);
        command.args(arguments);
        host_environment::prepare_host_tool_command(&mut command)?;
        let output = run_captured(
            &mut command,
            &format!("toolchain probe `{}`", program.display()),
            Some(std::time::Instant::now() + Duration::from_secs(30)),
            &|| false,
        )
        .map_err(|error| error.to_string())
        .map_err(|error| {
            let kind = if error.contains("timed out") {
                io::ErrorKind::TimedOut
            } else {
                io::ErrorKind::Other
            };
            io::Error::new(kind, error)
        })?;
        Ok(ProbeCommandOutput {
            success: output.status.success(),
            stdout: output.stdout,
            stderr: output.stderr,
        })
    }

    fn compile_rust_target(
        &self,
        rustc: &Path,
        target: &str,
    ) -> io::Result<RustTargetCompileOutput> {
        target_compile::compile_host_rust_target(rustc, target)
    }
}

pub(super) fn resolve_rust_target(
    system: &impl ProbeSystem,
    target: &str,
) -> Result<RustTargetProbe, ProbeIssue> {
    let rustc_candidate = configured_or_path_tool(system, "RUSTC", "rustc", "Rust compiler")?;
    let sysroot_output = run_required(
        system,
        &rustc_candidate,
        &["--print", "sysroot"],
        "Rust compiler sysroot probe",
    )?;
    let sysroot_text = required_stdout_line(&sysroot_output, "Rust compiler sysroot probe")?;
    let sysroot = canonical_directory(
        system,
        &absolute_observed_path(system, sysroot_text, "Rust compiler sysroot")?,
        "Rust compiler sysroot",
    )?;

    let rustc_path = sysroot.join("bin").join(platform_binary_name("rustc"));
    if !system.is_file(&rustc_path) {
        return Err(ProbeIssue::failed(format!(
            "Rust sysroot `{}` does not contain {}",
            sysroot.display(),
            rustc_path.display()
        )));
    }
    let rustc_path = canonical_file(system, &rustc_path, "actual Rust compiler")?;
    let version_output = run_required(
        system,
        &rustc_path,
        &["-vV"],
        "actual Rust compiler version probe",
    )?;
    required_stdout_text(&version_output, "actual Rust compiler version probe")?;
    let rustc = observed_executable_identity(system, &rustc_path, "actual Rust compiler")?;

    let target_output = run_required(
        system,
        &rustc_path,
        &["--target", target, "--print", "target-libdir"],
        &format!("Rust target `{target}` probe"),
    )?;
    let target_text =
        required_stdout_line(&target_output, &format!("Rust target `{target}` probe"))?;
    let target_candidate = absolute_observed_path(
        system,
        target_text,
        &format!("Rust target `{target}` libdir"),
    )?;
    if !system.is_dir(&target_candidate) {
        return Err(ProbeIssue::unavailable(format!(
            "Rust target `{target}` is not installed at {}",
            target_candidate.display()
        )));
    }
    let target_libdir = canonical_directory(
        system,
        &target_candidate,
        &format!("Rust target `{target}` libdir"),
    )?;
    let external_linker = if target == WEB_RUST_TARGET {
        Some(web_linker::resolve_web_rust_lld(
            system,
            &sysroot,
            &version_output,
        )?)
    } else {
        None
    };
    target_compile::require_target_compilation(system, &rustc_path, target)?;
    let rustc_after_probe = observed_executable_identity(
        system,
        &rustc_path,
        "actual Rust compiler after target probe",
    )?;
    if rustc_after_probe != rustc {
        return Err(ProbeIssue::failed(format!(
            "actual Rust compiler `{}` changed during the target `{target}` compile probe",
            rustc_path.display()
        )));
    }
    if let Some(linker) = &external_linker {
        let linker_after_probe = observed_executable_identity(
            system,
            linker.canonical_path(),
            "Web Rust linker after target probe",
        )?;
        if linker_after_probe != *linker {
            return Err(ProbeIssue::failed(format!(
                "Web Rust linker `{}` changed during the target `{target}` compile probe",
                linker.canonical_path().display()
            )));
        }
    }

    let sysroot_cargo = sysroot.join("bin").join(platform_binary_name("cargo"));
    let cargo_path = if system.is_file(&sysroot_cargo) {
        canonical_file(system, &sysroot_cargo, "Cargo executable")?
    } else {
        find_path_tool(system, "cargo")?.ok_or_else(|| {
            ProbeIssue::unavailable("Cargo executable `cargo` was not found on PATH")
        })?
    };
    let cargo_output = run_required(system, &cargo_path, &["--version"], "Cargo version probe")?;
    required_stdout_text(&cargo_output, "Cargo version probe")?;

    let cargo = observed_executable_identity(system, &cargo_path, "Cargo executable")?;
    Ok(RustTargetProbe {
        rustc,
        cargo,
        external_linker,
        target_libdir,
    })
}

pub(super) fn observed_executable_identity(
    system: &impl ProbeSystem,
    path: &Path,
    label: &str,
) -> Result<ExecutableFileIdentity, ProbeIssue> {
    let canonical_path = canonical_file(system, path, label)?;
    system
        .executable_identity(&canonical_path)
        .map_err(|error| {
            ProbeIssue::failed(format!(
                "{label} `{}` could not be captured from one executable handle: {error}",
                canonical_path.display()
            ))
        })
}

pub(super) fn canonical_directory(
    system: &impl ProbeSystem,
    path: &Path,
    label: &str,
) -> Result<PathBuf, ProbeIssue> {
    if !system.is_dir(path) {
        return Err(ProbeIssue::failed(format!(
            "{label} `{}` is not a directory",
            path.display()
        )));
    }
    let canonical = system.canonicalize(path).map_err(|error| {
        ProbeIssue::failed(format!(
            "{label} `{}` could not be canonicalized: {error}",
            path.display()
        ))
    })?;
    require_absolute_utf8(&canonical, label)?;
    Ok(canonical)
}

pub(super) fn find_path_tool(
    system: &impl ProbeSystem,
    name: &str,
) -> Result<Option<PathBuf>, ProbeIssue> {
    let Some(path) = system.var_os("PATH") else {
        return Ok(None);
    };
    let current_dir = system.current_dir().map_err(|error| {
        ProbeIssue::failed(format!("current directory could not be resolved: {error}"))
    })?;
    for directory in std::env::split_paths(&path) {
        let directory = if directory.as_os_str().is_empty() {
            current_dir.clone()
        } else if directory.is_absolute() {
            directory
        } else {
            current_dir.join(directory)
        };
        for binary in platform_binary_candidates(name) {
            let candidate = directory.join(binary);
            if system.is_file(&candidate) {
                require_absolute_utf8(&candidate, name)?;
                return Ok(Some(candidate));
            }
        }
    }
    Ok(None)
}

pub(super) fn run_required(
    system: &impl ProbeSystem,
    program: &Path,
    arguments: &[&str],
    label: &str,
) -> Result<ProbeCommandOutput, ProbeIssue> {
    let output = system.run(program, arguments).map_err(|error| {
        ProbeIssue::failed(format!(
            "{label} could not execute `{}`: {error}",
            program.display()
        ))
    })?;
    if output.success {
        Ok(output)
    } else {
        let detail = command_detail(&output);
        Err(ProbeIssue::failed(format!(
            "{label} `{}` failed{detail}",
            program.display()
        )))
    }
}

pub(super) fn required_stdout_line<'a>(
    output: &'a ProbeCommandOutput,
    label: &str,
) -> Result<&'a str, ProbeIssue> {
    let stdout = std::str::from_utf8(&output.stdout)
        .map_err(|_| ProbeIssue::failed(format!("{label} stdout is not UTF-8")))?;
    let stdout = stdout.trim();
    if stdout.is_empty() || stdout.contains('\n') {
        return Err(ProbeIssue::failed(format!(
            "{label} did not return one non-empty line"
        )));
    }
    Ok(stdout)
}

pub(super) fn required_stdout_text<'a>(
    output: &'a ProbeCommandOutput,
    label: &str,
) -> Result<&'a str, ProbeIssue> {
    let stdout = std::str::from_utf8(&output.stdout)
        .map_err(|_| ProbeIssue::failed(format!("{label} stdout is not UTF-8")))?;
    let stdout = stdout.trim();
    if stdout.is_empty() {
        return Err(ProbeIssue::failed(format!(
            "{label} did not return non-empty stdout"
        )));
    }
    Ok(stdout)
}

pub(super) fn configured_or_path_tool(
    system: &impl ProbeSystem,
    environment_variable: &str,
    name: &str,
    label: &str,
) -> Result<PathBuf, ProbeIssue> {
    if let Some(configured) = system.var_os(environment_variable) {
        if configured.is_empty() {
            return Err(ProbeIssue::failed(format!(
                "{environment_variable} is empty"
            )));
        }
        let configured = PathBuf::from(configured);
        let candidate = if configured.components().count() == 1 {
            find_path_tool(system, configured.to_string_lossy().as_ref())?.ok_or_else(|| {
                ProbeIssue::failed(format!(
                    "{environment_variable} names `{}`, which was not found on PATH",
                    configured.display()
                ))
            })?
        } else if configured.is_absolute() {
            configured
        } else {
            system
                .current_dir()
                .map_err(|error| {
                    ProbeIssue::failed(format!(
                        "current directory could not resolve {environment_variable}: {error}"
                    ))
                })?
                .join(configured)
        };
        if !system.is_file(&candidate) {
            return Err(ProbeIssue::failed(format!(
                "{environment_variable} points at `{}`, which is not a file",
                candidate.display()
            )));
        }
        require_absolute_utf8(&candidate, label)?;
        return Ok(candidate);
    }
    find_path_tool(system, name)?
        .ok_or_else(|| ProbeIssue::unavailable(format!("{label} `{name}` was not found on PATH")))
}

pub(super) fn absolute_observed_path(
    system: &impl ProbeSystem,
    text: &str,
    label: &str,
) -> Result<PathBuf, ProbeIssue> {
    let path = PathBuf::from(text);
    let path = if path.is_absolute() {
        path
    } else {
        system
            .current_dir()
            .map_err(|error| {
                ProbeIssue::failed(format!(
                    "current directory could not resolve {label}: {error}"
                ))
            })?
            .join(path)
    };
    require_absolute_utf8(&path, label)?;
    Ok(path)
}

pub(super) fn canonical_file(
    system: &impl ProbeSystem,
    path: &Path,
    label: &str,
) -> Result<PathBuf, ProbeIssue> {
    let canonical = system.canonicalize(path).map_err(|error| {
        ProbeIssue::failed(format!(
            "{label} `{}` could not be canonicalized: {error}",
            path.display()
        ))
    })?;
    if !system.is_file(&canonical) {
        return Err(ProbeIssue::failed(format!(
            "{label} canonical path `{}` is not a file",
            canonical.display()
        )));
    }
    require_absolute_utf8(&canonical, label)?;
    Ok(canonical)
}

fn require_absolute_utf8(path: &Path, label: &str) -> Result<(), ProbeIssue> {
    if !path.is_absolute() {
        return Err(ProbeIssue::failed(format!(
            "{label} path `{}` is not absolute",
            path.display()
        )));
    }
    if path.to_str().is_none() {
        return Err(ProbeIssue::failed(format!(
            "{label} path is not valid UTF-8"
        )));
    }
    Ok(())
}

fn command_detail(output: &ProbeCommandOutput) -> String {
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let text = if stderr.trim().is_empty() {
        stdout.trim()
    } else {
        stderr.trim()
    };
    if text.is_empty() {
        String::new()
    } else {
        format!(": {text}")
    }
}

fn platform_binary_name(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_owned()
    }
}

fn platform_binary_candidates(name: &str) -> [String; 2] {
    [name.to_owned(), format!("{name}.exe")]
}

#[cfg(test)]
#[path = "../../../tests/contract/execution/probes/toolchain/test_support/mod.rs"]
pub(super) mod test_support;

#[cfg(test)]
#[path = "../../../tests/contract/execution/probes/toolchain/mod.rs"]
mod tests;
