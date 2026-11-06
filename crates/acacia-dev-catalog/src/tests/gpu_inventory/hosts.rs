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
    gate_holds(host.unwrap_or("any"))
}

pub(super) fn gate_holds(host: &str) -> bool {
    use crate::rows::Host;

    let here = if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Host::MacOsAarch64
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Host::LinuxX86_64
    } else {
        Host::Any
    };
    here.admits(host)
}
