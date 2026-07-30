use std::path::{Path, PathBuf};

use super::{
    observed_executable_identity, run_required, ExecutableFileIdentity, ProbeCommandOutput,
    ProbeIssue, ProbeSystem,
};

pub(super) fn resolve_web_rust_lld(
    system: &impl ProbeSystem,
    sysroot: &Path,
    rustc_version: &ProbeCommandOutput,
) -> Result<ExecutableFileIdentity, ProbeIssue> {
    let host = rustc_host_triple(rustc_version)?;
    let directory = sysroot.join("lib/rustlib").join(host).join("bin");
    let candidate = find_rust_lld(system, &directory)?;
    let retained = observed_executable_identity(system, &candidate, "Web Rust linker")?;
    let output = run_required(
        system,
        retained.canonical_path(),
        &["-flavor", "wasm", "--version"],
        "Web Rust linker probe",
    )?;
    let stdout = std::str::from_utf8(&output.stdout)
        .map_err(|_| ProbeIssue::failed("Web Rust linker probe stdout is not UTF-8"))?
        .trim();
    if stdout.is_empty() {
        return Err(ProbeIssue::failed(
            "Web Rust linker probe returned empty stdout",
        ));
    }
    let observed =
        observed_executable_identity(system, retained.canonical_path(), "Web Rust linker")?;
    if observed != retained {
        return Err(ProbeIssue::failed(format!(
            "Web Rust linker `{}` changed during its version probe",
            retained.canonical_path().display()
        )));
    }
    Ok(retained)
}

fn rustc_host_triple(output: &ProbeCommandOutput) -> Result<&str, ProbeIssue> {
    let stdout = std::str::from_utf8(&output.stdout)
        .map_err(|_| ProbeIssue::failed("actual Rust compiler version stdout is not UTF-8"))?;
    let hosts = stdout
        .lines()
        .filter_map(|line| line.strip_prefix("host: "))
        .collect::<Vec<_>>();
    let [host] = hosts.as_slice() else {
        return Err(ProbeIssue::failed(
            "actual Rust compiler version did not report exactly one host triple",
        ));
    };
    if host.is_empty()
        || !host
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
    {
        return Err(ProbeIssue::failed(format!(
            "actual Rust compiler reported invalid host triple `{host}`"
        )));
    }
    Ok(host)
}

fn find_rust_lld(system: &impl ProbeSystem, directory: &Path) -> Result<PathBuf, ProbeIssue> {
    for name in ["rust-lld", "rust-lld.exe"] {
        let candidate = directory.join(name);
        if system.is_file(&candidate) {
            return Ok(candidate);
        }
    }
    Err(ProbeIssue::failed(format!(
        "retained Rust sysroot has no Web linker in `{}`",
        directory.display()
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_triple_is_exact_and_single() {
        let output = ProbeCommandOutput {
            success: true,
            stdout: b"rustc 1.90.0\nhost: aarch64-apple-darwin\nLLVM version: 20\n".to_vec(),
            stderr: Vec::new(),
        };
        assert_eq!(rustc_host_triple(&output).unwrap(), "aarch64-apple-darwin");

        let duplicate = ProbeCommandOutput {
            success: true,
            stdout: b"host: first\nhost: second\n".to_vec(),
            stderr: Vec::new(),
        };
        assert!(rustc_host_triple(&duplicate).is_err());
    }
}
