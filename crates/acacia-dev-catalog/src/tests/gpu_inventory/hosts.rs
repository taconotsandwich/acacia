// Backend sources whose live tests require a particular platform.
const SOURCE_HOSTS: &[(&str, &str)] = &[
    (
        "crates/acacia-rhi-ash/src/tests/vulkan/interop/mod.rs",
        "linux-x86_64",
    ),
    (
        "crates/acacia-video-vulkan/src/tests/backend.rs",
        "linux-x86_64",
    ),
    (
        "crates/acacia-video-vulkan/src/tests/conformance.rs",
        "linux-x86_64",
    ),
];

pub(super) fn source_runs_here(source: &str) -> bool {
    let host = SOURCE_HOSTS
        .iter()
        .find_map(|(path, host)| (*path == source).then_some(*host));
    gate_holds(host)
}

pub(super) fn gate_holds(host: Option<&str>) -> bool {
    use crate::rows::Host;

    let here = if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Some(Host::MacOsAarch64)
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some(Host::LinuxX86_64)
    } else {
        None
    };
    match here {
        Some(here) => here.admits(host),
        None => match host {
            None => true,
            Some("dev-support-environment" | "macos" | "macos-aarch64" | "linux" | "linux-x86_64") => false,
            Some(host) => panic!("unknown GPU host `{host}`"),
        },
    }
}
