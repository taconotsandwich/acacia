use super::{
    toolchain::{resolve_rust_target, HostProbeSystem, ProbeIssue, ProbeSystem, WEB_RUST_TARGET},
    CapabilityProbeFacts, ConcreteProbeResult, WebToolchainOwner,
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
mod tests {
    use std::path::PathBuf;

    use super::super::toolchain::test_support::TestProbeSystem;
    use super::*;

    fn binary(name: &str) -> String {
        if cfg!(windows) {
            format!("{name}.exe")
        } else {
            name.to_owned()
        }
    }

    fn installed_web(label: &str) -> (TestProbeSystem, PathBuf) {
        let mut system = TestProbeSystem::new(label);
        let path = system.root().join("path");
        let sysroot = system.root().join("rust");
        let rustc_shim = path.join(binary("rustc"));
        let rustc = sysroot.join("bin").join(binary("rustc"));
        let cargo = sysroot.join("bin").join(binary("cargo"));
        let host = "x86_64-unknown-linux-gnu";
        let rust_lld = sysroot
            .join("lib/rustlib")
            .join(host)
            .join("bin")
            .join(binary("rust-lld"));
        let target_libdir = sysroot
            .join("lib/rustlib")
            .join(WEB_RUST_TARGET)
            .join("lib");
        system.add_path_directory(path);
        for file in [
            rustc_shim.clone(),
            rustc.clone(),
            cargo.clone(),
            rust_lld.clone(),
            target_libdir.join("libcore-reviewed.rlib"),
            target_libdir.join("libstd-reviewed.rlib"),
        ] {
            system.add_file(file);
        }
        system.command(
            rustc_shim,
            &["--print", "sysroot"],
            true,
            &format!("{}\n", sysroot.display()),
            "",
        );
        system.command(
            rustc.clone(),
            &["-vV"],
            true,
            &format!("rustc reviewed\nhost: {host}\n"),
            "",
        );
        system.command(
            rust_lld,
            &["-flavor", "wasm", "--version"],
            true,
            "LLD reviewed\n",
            "",
        );
        system.command(
            rustc.clone(),
            &["--target", WEB_RUST_TARGET, "--print", "target-libdir"],
            true,
            &format!("{}\n", target_libdir.display()),
            "",
        );
        system.successful_target_compilation(rustc, WEB_RUST_TARGET);
        system.command(cargo, &["--version"], true, "cargo reviewed\n", "");
        (system, target_libdir)
    }

    #[test]
    fn available_web_probe_retains_actual_rustc_and_exact_target() {
        let (system, target_libdir) = installed_web("web-available");
        let ConcreteProbeResult::Available { facts, owner } = web_toolchain_probe_with(&system)
        else {
            panic!("complete Web toolchain must be available");
        };
        assert_eq!(
            facts,
            CapabilityProbeFacts::WebToolchain {
                rustc_path: system.root().join("rust/bin").join(binary("rustc")),
                target: WEB_RUST_TARGET.to_owned(),
            }
        );
        assert_eq!(owner.target_libdir(), target_libdir);
    }

    #[test]
    fn missing_web_target_is_unavailable() {
        let (mut system, target_libdir) = installed_web("web-target-absent");
        system.remove_dir_tree(&target_libdir);
        assert!(matches!(
            web_toolchain_probe_with(&system),
            ConcreteProbeResult::Unavailable { .. }
        ));
    }

    #[test]
    fn executable_rustc_failure_is_failed() {
        let (mut system, _) = installed_web("web-rustc-failed");
        let rustc = system.root().join("rust/bin").join(binary("rustc"));
        system.command(rustc, &["-vV"], false, "", "broken compiler");
        assert!(matches!(
            web_toolchain_probe_with(&system),
            ConcreteProbeResult::Failed { .. }
        ));
    }
}
