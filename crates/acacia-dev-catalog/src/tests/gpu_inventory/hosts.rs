pub(super) fn source_runs_here(source: &str) -> bool {
    gate_holds(crate::gpu_sources::source_host(source))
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
