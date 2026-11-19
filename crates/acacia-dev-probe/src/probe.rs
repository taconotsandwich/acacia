use std::{
    ffi::OsString,
    io::ErrorKind,
    path::PathBuf,
    process::{Command, ExitCode, Output},
    sync::OnceLock,
};

use acacia_gpu::{
    DeviceClass, GpuDevice, GpuError, SoftwareAdapterPolicy, VideoDecodeProfile,
    test_helpers::{GpuProbeFailure, GpuProbeFailureClass},
};

use acacia_dev_support::cargo_target::current_host_triple;

use crate::ui_session::{linux_kde_session_unavailable, macos_gui_session_unavailable};

const GPU_ADAPTER_ENV: &str = "ACACIA_GPU_TEST_ADAPTER";
const IOS_DEVICE_ID_ENV: &str = "ACACIA_ACCEPTANCE_IOS_DEVICE_ID";
const WINDOWS_DEVICE_ID_ENV: &str = "ACACIA_ACCEPTANCE_WINDOWS_DEVICE_ID";
const QEMU: Tool = Tool {
    program: "qemu-system-aarch64",
    version: &["--version"],
};
const KIND: Tool = Tool {
    program: "kind",
    version: &["version"],
};
// Without --client it also asks a cluster, which the step creates later.
const KUBECTL: Tool = Tool {
    program: "kubectl",
    version: &["version", "--client"],
};
/// The engines acacia-cli's server image tests and scripts look for, in the
/// order build-base-images tries them; each takes whichever answers `info`.
const OCI_ENGINES: [&str; 2] = ["docker", "podman"];

/// A program a step runs, ready when its version query runs.
#[derive(Clone, Copy, Debug)]
struct Tool {
    program: &'static str,
    version: &'static [&'static str],
}

// The step runner reads these statuses; 77 is the automake convention for a
// test that could not run here.
const READY_STATUS: u8 = 0;
const FAILED_STATUS: u8 = 1;
const USAGE_STATUS: u8 = 2;
const UNAVAILABLE_STATUS: u8 = 77;

static HARDWARE_GPU_DEVICE_PREFLIGHT: OnceLock<Result<GpuDevice, GpuProbeFailure>> =
    OnceLock::new();
static SOFTWARE_GPU_DEVICE_PREFLIGHT: OnceLock<Result<GpuDevice, GpuProbeFailure>> =
    OnceLock::new();
static ANY_GPU_DEVICE_PREFLIGHT: OnceLock<Result<GpuDevice, GpuProbeFailure>> = OnceLock::new();
static LINUX_NETWORK_ISOLATION_PREFLIGHT: OnceLock<Result<(), String>> = OnceLock::new();

#[derive(Debug, Eq, PartialEq)]
enum CapabilityPreflight {
    Ready,
    Unavailable(String),
    Failed(String),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ProbeKind {
    GpuAdapter,
    Av1VideoDecodeQueue,
    AppleHardwareAv1Decoder,
    AudioOutputDevice,
    LinuxNetworkIsolation,
    PackedPlayerHost,
    IosDevice,
    WindowsDevice,
    LinuxKdeGui,
    MacOsGui,
    ChromeForTesting,
    Qemu,
    OciEngine,
    Kind,
    Kubectl,
}

impl ProbeKind {
    const ALL: [Self; 15] = [
        Self::GpuAdapter,
        Self::Av1VideoDecodeQueue,
        Self::AppleHardwareAv1Decoder,
        Self::AudioOutputDevice,
        Self::LinuxNetworkIsolation,
        Self::PackedPlayerHost,
        Self::IosDevice,
        Self::WindowsDevice,
        Self::LinuxKdeGui,
        Self::MacOsGui,
        Self::ChromeForTesting,
        Self::Qemu,
        Self::OciEngine,
        Self::Kind,
        Self::Kubectl,
    ];

    const fn name(self) -> &'static str {
        match self {
            Self::GpuAdapter => "gpu-adapter",
            Self::Av1VideoDecodeQueue => "av1-video-decode-queue",
            Self::AppleHardwareAv1Decoder => "apple-hardware-av1-decoder",
            Self::AudioOutputDevice => "audio-output-device",
            Self::LinuxNetworkIsolation => "linux-network-isolation",
            Self::PackedPlayerHost => "packed-player-host",
            Self::IosDevice => "ios-device",
            Self::WindowsDevice => "windows-device",
            Self::LinuxKdeGui => "linux-kde-gui",
            Self::MacOsGui => "macos-gui",
            Self::ChromeForTesting => "chrome-for-testing",
            Self::Qemu => "qemu",
            Self::OciEngine => "oci-engine",
            Self::Kind => "kind",
            Self::Kubectl => "kubectl",
        }
    }

    /// The decision the verifier's preflight makes for a step that needs this
    /// capability, read from this process's environment instead of the step's.
    fn preflight(self) -> CapabilityPreflight {
        let adapter = std::env::var(GPU_ADAPTER_ENV).ok();
        let adapter = adapter.as_deref();
        match self {
            Self::GpuAdapter => classify_gpu_adapter(cached_gpu_device(adapter).map(|device| {
                // The probe's output lands in the step log, so a GPU step's
                // failure names the adapter it ran on.
                let info = device.adapter_info();
                eprintln!(
                    "{}",
                    gpu_adapter_line(
                        &device.backend().name,
                        &info.name,
                        info.driver.as_deref(),
                        info.device_class
                    )
                );
            })),
            Self::Av1VideoDecodeQueue => {
                classify_av1_video_decode_queue(av1_video_decode_support(adapter))
            }
            Self::AppleHardwareAv1Decoder => {
                classify_apple_av1_hardware_decoder(probe_apple_av1_hardware_decoder())
            }
            Self::AudioOutputDevice => {
                classify_audio_output_device(acacia_audio::probe_default_audio_output_device())
            }
            Self::LinuxNetworkIsolation => {
                classify_network_isolation(cached_network_isolation_probe())
            }
            Self::PackedPlayerHost => packed_player_host_preflight(),
            Self::IosDevice => preflight_target_device(TargetDevice::Ios, &mut std::env::var_os),
            Self::WindowsDevice => {
                preflight_target_device(TargetDevice::Windows, &mut std::env::var_os)
            }
            Self::LinuxKdeGui => ui_session_preflight(linux_kde_session_unavailable()),
            Self::MacOsGui => ui_session_preflight(macos_gui_session_unavailable()),
            Self::ChromeForTesting => {
                classify_chrome_for_testing(acacia_chrome_for_testing::chrome_for_testing())
            }
            Self::Qemu => tool_preflight(self, QEMU),
            Self::OciEngine => classify_oci_engines(
                OCI_ENGINES
                    .into_iter()
                    .map(|engine| (engine, Command::new(engine).arg("info").output())),
            ),
            Self::Kind => tool_preflight(self, KIND),
            Self::Kubectl => tool_preflight(self, KUBECTL),
        }
    }
}

pub(crate) fn probe(args: &[String]) -> ExitCode {
    let (status, message) = probe_with(args, ProbeKind::preflight);
    if let Some(message) = message {
        eprintln!("{message}");
    }
    ExitCode::from(status)
}

fn probe_with(
    args: &[String],
    preflight: impl FnOnce(ProbeKind) -> CapabilityPreflight,
) -> (u8, Option<String>) {
    let kind = match args {
        [name] => ProbeKind::ALL.into_iter().find(|kind| kind.name() == name),
        _ => None,
    };
    let Some(kind) = kind else {
        let kinds = ProbeKind::ALL.map(ProbeKind::name).join("|");
        return (
            USAGE_STATUS,
            Some(format!("usage: acacia-dev-probe <{kinds}>")),
        );
    };
    match preflight(kind) {
        CapabilityPreflight::Ready => (READY_STATUS, None),
        CapabilityPreflight::Unavailable(reason) => (UNAVAILABLE_STATUS, Some(reason)),
        CapabilityPreflight::Failed(reason) => (FAILED_STATUS, Some(reason)),
    }
}

fn ui_session_preflight(unavailable: Option<String>) -> CapabilityPreflight {
    unavailable.map_or(CapabilityPreflight::Ready, CapabilityPreflight::Unavailable)
}

#[derive(Clone, Copy, Debug)]
enum TargetDevice {
    Ios,
    Windows,
}

fn preflight_target_device(
    device: TargetDevice,
    environment: &mut impl FnMut(&'static str) -> Option<OsString>,
) -> CapabilityPreflight {
    let (variable, setup) = match device {
        TargetDevice::Ios => (
            IOS_DEVICE_ID_ENV,
            "; boot an iOS simulator and export its UDID",
        ),
        TargetDevice::Windows => (WINDOWS_DEVICE_ID_ENV, ""),
    };
    match environment(variable) {
        None => CapabilityPreflight::Unavailable(format!(
            "required target-device capability is unavailable: {variable} is not set{setup}"
        )),
        Some(value) if value.is_empty() => CapabilityPreflight::Failed(format!(
            "target-device capability preflight failed: {variable} is empty"
        )),
        Some(_) => CapabilityPreflight::Ready,
    }
}

fn cached_gpu_device(adapter: Option<&str>) -> Result<GpuDevice, GpuProbeFailure> {
    match adapter {
        Some("hardware") => HARDWARE_GPU_DEVICE_PREFLIGHT
            .get_or_init(|| probe_gpu_adapter("hardware"))
            .clone(),
        Some("software") => SOFTWARE_GPU_DEVICE_PREFLIGHT
            .get_or_init(|| probe_gpu_adapter("software"))
            .clone(),
        Some("any") => ANY_GPU_DEVICE_PREFLIGHT
            .get_or_init(|| probe_gpu_adapter("any"))
            .clone(),
        _ => Err(GpuProbeFailure::new(
            GpuProbeFailureClass::InitializationFailed,
            "required GPU step has no valid adapter policy",
        )),
    }
}

fn av1_video_decode_support(adapter: Option<&str>) -> Result<Option<bool>, GpuProbeFailure> {
    cached_gpu_device(adapter).and_then(|device| {
        device
            .video_decode_profile_support(VideoDecodeProfile::Av1Main8Bit420)
            .map_err(GpuProbeFailure::from)
    })
}

fn cached_network_isolation_probe() -> Result<(), String> {
    LINUX_NETWORK_ISOLATION_PREFLIGHT
        .get_or_init(probe_network_isolation)
        .clone()
}

fn probe_network_isolation() -> Result<(), String> {
    run_network_isolation_probe_part(
        "mapped user and network namespace creation",
        &["--user", "--map-root-user", "--net", "--", "true"],
    )?;
    run_network_isolation_probe_part(
        "private loopback activation",
        &[
            "--user",
            "--map-root-user",
            "--net",
            "--",
            "ip",
            "link",
            "set",
            "lo",
            "up",
        ],
    )?;
    run_network_isolation_probe_part(
        "netem qdisc lifecycle",
        &[
            "--user",
            "--map-root-user",
            "--net",
            "--",
            "sh",
            "-c",
            "ip link set lo up && tc qdisc add dev lo root netem delay 1ms && tc qdisc del dev lo root",
        ],
    )
}

fn run_network_isolation_probe_part(part: &str, arguments: &[&str]) -> Result<(), String> {
    let output = Command::new("unshare")
        .args(arguments)
        .output()
        .map_err(|error| {
            format!(
                "{part} failed to launch unshare: {error}; child stderr: <unavailable because the child did not start>"
            )
        })?;
    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stderr = if stderr.trim().is_empty() {
        "<empty>"
    } else {
        stderr.trim()
    };
    Err(format!(
        "{part} failed: unshare exited with {}; child stderr: {stderr}",
        output.status
    ))
}

fn packed_player_host_preflight() -> CapabilityPreflight {
    packed_player_host_preflight_for(current_host_triple())
}

fn packed_player_host_preflight_for(current_host: Option<&str>) -> CapabilityPreflight {
    const MACOS: &str = "aarch64-apple-darwin";
    const LINUX: &str = "x86_64-unknown-linux-gnu";

    const WINDOWS_GNU: &str = "x86_64-pc-windows-gnu";
    const WINDOWS_MSVC: &str = "x86_64-pc-windows-msvc";

    match current_host {
        Some(MACOS | LINUX | WINDOWS_GNU | WINDOWS_MSVC) => CapabilityPreflight::Ready,
        Some(current) => CapabilityPreflight::Unavailable(format!(
            "required packed-player-host capability is unavailable: wanted the {MACOS}, {LINUX}, \
             {WINDOWS_GNU} or {WINDOWS_MSVC} platform row; current host is {current}"
        )),
        None => CapabilityPreflight::Unavailable(format!(
            "required packed-player-host capability is unavailable: wanted the {MACOS}, {LINUX}, \
             {WINDOWS_GNU} or {WINDOWS_MSVC} platform row; current host is {} {}",
            std::env::consts::OS,
            std::env::consts::ARCH
        )),
    }
}

fn probe_gpu_adapter(adapter: &'static str) -> Result<GpuDevice, GpuProbeFailure> {
    let mut config = acacia_gpu::GraphicsConfig::default();
    let expected = match adapter {
        "hardware" => SoftwareAdapterPolicy::Forbid,
        "software" => SoftwareAdapterPolicy::Require,
        "any" => SoftwareAdapterPolicy::Allow,
        _ => unreachable!("validated GPU adapter policy"),
    };
    config.adapter.software = expected;
    GpuDevice::new_with_config(&config)
        .and_then(|device| {
            let selected = device.adapter_info().device_class;
            if expected.admits(selected) {
                Ok(device)
            } else {
                Err(GpuError::Command(format!(
                    "required {adapter} adapter, selected '{}' with class {selected:?}",
                    device.adapter_info().name
                )))
            }
        })
        .map_err(GpuProbeFailure::from)
}

fn classify_av1_video_decode_queue(
    result: Result<Option<bool>, GpuProbeFailure>,
) -> CapabilityPreflight {
    match result {
        Ok(Some(true)) => CapabilityPreflight::Ready,
        Ok(Some(false)) => CapabilityPreflight::Unavailable(
            "required av1-video-decode-queue capability is unavailable: the selected adapter \
             exposes no AV1 Main 8-bit 4:2:0 decode queue"
                .to_string(),
        ),
        Ok(None) => CapabilityPreflight::Unavailable(
            "required av1-video-decode-queue capability is unavailable: the selected GPU \
             backend does not surface video decode profiles"
                .to_string(),
        ),
        Err(failure) if failure.class == GpuProbeFailureClass::AdapterUnavailable => {
            CapabilityPreflight::Unavailable(format!(
                "required av1-video-decode-queue capability is unavailable: {}",
                gpu_failure_detail(&failure)
            ))
        }
        Err(failure) => CapabilityPreflight::Failed(format!(
            "av1-video-decode-queue capability preflight failed: {}",
            gpu_failure_detail(&failure)
        )),
    }
}

fn classify_apple_av1_hardware_decoder(supported: Option<bool>) -> CapabilityPreflight {
    match supported {
        Some(true) => CapabilityPreflight::Ready,
        Some(false) => CapabilityPreflight::Unavailable(
            "required apple-hardware-av1-decoder capability is unavailable: VideoToolbox reports \
             no hardware AV1 decoder"
                .to_string(),
        ),
        None => CapabilityPreflight::Unavailable(
            "required apple-hardware-av1-decoder capability is unavailable: this is not an Apple \
             host"
                .to_string(),
        ),
    }
}

#[cfg(target_vendor = "apple")]
fn probe_apple_av1_hardware_decoder() -> Option<bool> {
    const AV1_CODEC_TYPE: u32 = u32::from_be_bytes(*b"av01");

    #[link(name = "VideoToolbox", kind = "framework")]
    unsafe extern "C" {
        #[link_name = "VTIsHardwareDecodeSupported"]
        fn vt_is_hardware_decode_supported(codec_type: u32) -> u8;
    }

    // SAFETY: VideoToolbox is linked for this Apple target and the AV1 fourcc
    // is the public codec type accepted by this side-effect-free query.
    Some(unsafe { vt_is_hardware_decode_supported(AV1_CODEC_TYPE) != 0 })
}

#[cfg(not(target_vendor = "apple"))]
fn probe_apple_av1_hardware_decoder() -> Option<bool> {
    None
}

fn gpu_adapter_line(backend: &str, name: &str, driver: Option<&str>, class: DeviceClass) -> String {
    let driver = driver
        .filter(|driver| !driver.is_empty())
        .unwrap_or("unknown");
    format!("gpu adapter: '{name}' on {backend}, driver {driver}, class {class:?}")
}

fn classify_gpu_adapter(result: Result<(), GpuProbeFailure>) -> CapabilityPreflight {
    match result {
        Ok(()) => CapabilityPreflight::Ready,
        Err(failure) if failure.class == GpuProbeFailureClass::AdapterUnavailable => {
            CapabilityPreflight::Unavailable(format!(
                "required gpu-adapter capability is unavailable: {}",
                gpu_failure_detail(&failure)
            ))
        }
        Err(failure) => CapabilityPreflight::Failed(format!(
            "gpu-adapter capability preflight failed: {}",
            gpu_failure_detail(&failure)
        )),
    }
}

fn classify_network_isolation(result: Result<(), String>) -> CapabilityPreflight {
    match result {
        Ok(()) => CapabilityPreflight::Ready,
        Err(reason) => CapabilityPreflight::Unavailable(format!(
            "required linux-network-isolation capability is unavailable: {reason}"
        )),
    }
}

fn classify_audio_output_device(result: Result<(), String>) -> CapabilityPreflight {
    match result {
        Ok(()) => CapabilityPreflight::Ready,
        Err(reason) => CapabilityPreflight::Unavailable(format!(
            "required audio-output-device capability is unavailable: {reason}"
        )),
    }
}

/// An unset browser variable leaves the host without the capability; one that
/// names anything but the pinned browser is a broken setup.
fn classify_chrome_for_testing(
    located: Result<PathBuf, acacia_chrome_for_testing::Missing>,
) -> CapabilityPreflight {
    match located {
        Ok(_) => CapabilityPreflight::Ready,
        Err(missing @ acacia_chrome_for_testing::Missing::NotConfigured) => {
            CapabilityPreflight::Unavailable(format!(
                "required chrome-for-testing capability is unavailable: {missing}"
            ))
        }
        Err(missing @ acacia_chrome_for_testing::Missing::Misconfigured(_)) => {
            CapabilityPreflight::Failed(format!(
                "chrome-for-testing capability preflight failed: {missing}"
            ))
        }
    }
}

fn tool_preflight(kind: ProbeKind, tool: Tool) -> CapabilityPreflight {
    classify_tool(
        kind,
        tool,
        Command::new(tool.program).args(tool.version).output(),
    )
}

/// A tool missing from PATH leaves the host without the capability; one that
/// is there but does not run is a broken setup.
fn classify_tool(
    kind: ProbeKind,
    tool: Tool,
    version: std::io::Result<Output>,
) -> CapabilityPreflight {
    let (kind, program) = (kind.name(), tool.program);
    match version {
        Ok(output) if output.status.success() => CapabilityPreflight::Ready,
        Ok(output) => CapabilityPreflight::Failed(format!(
            "{kind} capability preflight failed: {program} {} exited with {}",
            tool.version.join(" "),
            output.status
        )),
        Err(error) if error.kind() == ErrorKind::NotFound => CapabilityPreflight::Unavailable(
            format!("required {kind} capability is unavailable: {program} is not on PATH"),
        ),
        Err(error) => CapabilityPreflight::Failed(format!(
            "{kind} capability preflight failed: could not run {program}: {error}"
        )),
    }
}

/// Ready once an engine answers `info`. Engines that are not installed, or
/// whose `info` finds nothing serving them, leave the host without one; an
/// engine that cannot be started for another reason is a broken setup.
fn classify_oci_engines(
    answers: impl IntoIterator<Item = (&'static str, std::io::Result<Output>)>,
) -> CapabilityPreflight {
    let mut absent = Vec::new();
    let mut broken = Vec::new();
    for (engine, answer) in answers {
        match answer {
            Ok(output) if output.status.success() => return CapabilityPreflight::Ready,
            Ok(output) => {
                let stderr = String::from_utf8_lossy(&output.stderr);
                let said = stderr
                    .lines()
                    .rev()
                    .find(|line| !line.trim().is_empty())
                    .map_or_else(String::new, |line| format!(": {}", line.trim()));
                absent.push(format!("{engine} info exited with {}{said}", output.status));
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {
                absent.push(format!("{engine} is not on PATH"));
            }
            Err(error) => broken.push(format!("could not run {engine}: {error}")),
        }
    }
    if broken.is_empty() {
        CapabilityPreflight::Unavailable(format!(
            "required oci-engine capability is unavailable: {}",
            absent.join("; ")
        ))
    } else {
        CapabilityPreflight::Failed(format!(
            "oci-engine capability preflight failed: {}",
            broken.join("; ")
        ))
    }
}

fn gpu_failure_detail(failure: &GpuProbeFailure) -> String {
    format!(
        "class={} backend={:?} adapter={:?} message={:?}",
        failure.class.as_str(),
        failure.backend_name,
        failure.adapter_name,
        failure.message
    )
}

#[cfg(test)]
#[path = "tests/probe/mod.rs"]
mod tests;
