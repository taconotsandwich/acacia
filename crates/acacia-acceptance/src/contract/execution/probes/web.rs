use super::{
    CapabilityProbeFacts, ConcreteProbeResult, WebToolchainOwner,
    toolchain::{
        HostProbeSystem, ProbeIssue, ProbeSystem, WEB_RUST_TARGET, canonical_file, find_path_tool,
        observed_executable_identity, required_stdout_text, resolve_rust_target, run_required,
    },
};
use crate::executable_artifact::ExecutableFileIdentity;

pub(super) fn web_toolchain_probe() -> ConcreteProbeResult<WebToolchainOwner> {
    web_toolchain_probe_with(&HostProbeSystem)
}

fn web_toolchain_probe_with(system: &impl ProbeSystem) -> ConcreteProbeResult<WebToolchainOwner> {
    match inspect_web_toolchain(system) {
        Ok((facts, owner)) => ConcreteProbeResult::Available { facts, owner },
        Err(ProbeIssue::Unavailable(reason)) => ConcreteProbeResult::Unavailable { reason },
        Err(ProbeIssue::Failed(reason)) => ConcreteProbeResult::Failed { reason },
    }
}

fn inspect_web_toolchain(system: &impl ProbeSystem) -> Result<(CapabilityProbeFacts, WebToolchainOwner), ProbeIssue> {
    let rust = resolve_rust_target(system, WEB_RUST_TARGET)?;
    let facts = CapabilityProbeFacts::WebToolchain {
        rustc_path: rust.rustc.canonical_path().to_path_buf(),
        target: WEB_RUST_TARGET.to_owned(),
    };
    let rust_lld = rust
        .external_linker
        .ok_or_else(|| ProbeIssue::failed("Web Rust target probe did not retain its external linker"))?;
    let c_compiler = resolve_web_c_compiler(system)?;
    let owner = WebToolchainOwner::from_observed(rust.rustc, rust.cargo, rust_lld, c_compiler, rust.target_libdir)
        .map_err(|reason| ProbeIssue::failed(format!("Web toolchain owner could not be retained: {reason}")))?;
    Ok((facts, owner))
}

/// The `clang` first on PATH: the repository's `clang` local tool on a
/// developer host, the image's on a CI worker. cc-rs compiles the target's
/// C sources with it.
fn resolve_web_c_compiler(system: &impl ProbeSystem) -> Result<ExecutableFileIdentity, ProbeIssue> {
    let candidate = find_path_tool(system, "clang")?.ok_or_else(|| {
        ProbeIssue::unavailable(
            "Web C compiler `clang` was not found on PATH; install the repository's `clang` local tool",
        )
    })?;
    let path = canonical_file(system, &candidate, "Web C compiler")?;
    let version = run_required(system, &path, &["--version"], "Web C compiler version probe")?;
    required_stdout_text(&version, "Web C compiler version probe")?;
    observed_executable_identity(system, &path, "Web C compiler")
}

#[cfg(test)]
#[path = "../../../tests/contract/execution/probes/web/mod.rs"]
mod tests;
