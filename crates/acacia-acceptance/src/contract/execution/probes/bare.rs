use super::{
    BareToolchainOwner, CapabilityProbeFacts, ConcreteProbeResult,
    toolchain::{
        HostProbeSystem, ProbeIssue, ProbeSystem, absolute_observed_path, canonical_directory,
        canonical_file, configured_or_path_tool, observed_executable_identity,
        required_stdout_line, required_stdout_text, run_required,
    },
};

pub(super) const BARE_RUST_TARGET: &str = "aarch64-unknown-none";

pub(super) fn bare_toolchain_probe() -> ConcreteProbeResult<BareToolchainOwner> {
    bare_toolchain_probe_with(&HostProbeSystem)
}

fn bare_toolchain_probe_with(system: &impl ProbeSystem) -> ConcreteProbeResult<BareToolchainOwner> {
    match inspect_bare_toolchain(system) {
        Ok((facts, owner)) => ConcreteProbeResult::Available { facts, owner },
        Err(ProbeIssue::Unavailable(reason)) => ConcreteProbeResult::Unavailable { reason },
        Err(ProbeIssue::Failed(reason)) => ConcreteProbeResult::Failed { reason },
    }
}

fn inspect_bare_toolchain(
    system: &impl ProbeSystem,
) -> Result<(CapabilityProbeFacts, BareToolchainOwner), ProbeIssue> {
    let rustup_path = configured_or_path_tool(system, "RUSTUP", "rustup", "rustup")?;
    let installed = run_required(
        system,
        &rustup_path,
        &["target", "list", "--installed"],
        "installed Rust targets probe",
    )?;
    let installed = required_stdout_text(&installed, "installed Rust targets probe")?;
    if !installed
        .lines()
        .any(|line| line.trim() == BARE_RUST_TARGET)
    {
        return Err(ProbeIssue::unavailable(format!(
            "rustup target list --installed does not contain `{BARE_RUST_TARGET}`"
        )));
    }
    let rustup = observed_executable_identity(system, &rustup_path, "rustup")?;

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
    let rustc_path = canonical_file(
        system,
        &sysroot
            .join("bin")
            .join(format!("rustc{}", std::env::consts::EXE_SUFFIX)),
        "actual Rust compiler",
    )?;
    let version = run_required(
        system,
        &rustc_path,
        &["-vV"],
        "actual Rust compiler version probe",
    )?;
    let version = required_stdout_text(&version, "actual Rust compiler version probe")?;
    let host = version
        .lines()
        .find_map(|line| line.strip_prefix("host: "))
        .ok_or_else(|| ProbeIssue::failed("rustc -vV did not report a host triple"))?;
    let llvm_nm_candidate = sysroot
        .join("lib/rustlib")
        .join(host)
        .join("bin")
        .join(format!("llvm-nm{}", std::env::consts::EXE_SUFFIX));
    if !system.is_file(&llvm_nm_candidate) {
        return Err(ProbeIssue::unavailable(format!(
            "Rust toolchain sysroot has no llvm-nm at {}",
            llvm_nm_candidate.display()
        )));
    }
    let llvm_nm_path = canonical_file(system, &llvm_nm_candidate, "toolchain llvm-nm")?;
    let llvm_nm_version = run_required(
        system,
        &llvm_nm_path,
        &["--version"],
        "toolchain llvm-nm probe",
    )?;
    required_stdout_text(&llvm_nm_version, "toolchain llvm-nm probe")?;

    let rustc = observed_executable_identity(system, &rustc_path, "actual Rust compiler")?;
    let llvm_nm = observed_executable_identity(system, &llvm_nm_path, "toolchain llvm-nm")?;
    let facts = CapabilityProbeFacts::BareToolchain {
        rustup_path: rustup.canonical_path().to_path_buf(),
        rustc_path: rustc.canonical_path().to_path_buf(),
        llvm_nm_path: llvm_nm.canonical_path().to_path_buf(),
        target: BARE_RUST_TARGET.to_owned(),
    };
    let owner =
        BareToolchainOwner::from_observed(rustup, rustc, llvm_nm, BARE_RUST_TARGET.to_owned())
            .map_err(|reason| {
                ProbeIssue::failed(format!(
                    "bare toolchain owner could not be retained: {reason}"
                ))
            })?;
    Ok((facts, owner))
}
