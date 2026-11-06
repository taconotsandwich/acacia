use super::{
    CapabilityProbeFacts, ConcreteProbeResult, WebToolchainOwner,
    toolchain::{HostProbeSystem, ProbeIssue, ProbeSystem, WEB_RUST_TARGET, resolve_rust_target},
};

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

fn inspect_web_toolchain(
    system: &impl ProbeSystem,
) -> Result<(CapabilityProbeFacts, WebToolchainOwner), ProbeIssue> {
    let rust = resolve_rust_target(system, WEB_RUST_TARGET)?;
    let facts = CapabilityProbeFacts::WebToolchain {
        rustc_path: rust.rustc.canonical_path().to_path_buf(),
        target: WEB_RUST_TARGET.to_owned(),
    };
    let rust_lld = rust.external_linker.ok_or_else(|| {
        ProbeIssue::failed("Web Rust target probe did not retain its external linker")
    })?;
    let owner =
        WebToolchainOwner::from_observed(rust.rustc, rust.cargo, rust_lld, rust.target_libdir)
            .map_err(|reason| {
                ProbeIssue::failed(format!(
                    "Web toolchain owner could not be retained: {reason}"
                ))
            })?;
    Ok((facts, owner))
}

#[cfg(test)]
#[path = "../../../tests/contract/execution/probes/web/mod.rs"]
mod tests;
