use std::{
    ffi::{OsStr, OsString},
    io::ErrorKind,
    path::PathBuf,
    process::{Command, ExitCode, Output},
    sync::OnceLock,
};

use acacia_gpu::{
    DeviceClass, GpuDevice, GpuError, GraphicsConfig, SoftwareAdapterPolicy,
    test_helpers::{GpuProbeFailure, GpuProbeFailureClass},
};

use acacia_dev_support::cargo_target::current_host_triple;

use crate::ui_session::{linux_kde_session_unavailable, macos_gui_session_unavailable};

const GPU_ADAPTER_ENV: &str = "ACACIA_GPU_TEST_ADAPTER";
const REQUIRE_AV1_DECODE_ENV: &str = "ACACIA_REQUIRE_AV1_DECODE";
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
    VulkanAv1Decoder,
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
        Self::VulkanAv1Decoder,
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
            Self::VulkanAv1Decoder => "vulkan-av1-decoder",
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
        let av1_requirement = std::env::var_os(REQUIRE_AV1_DECODE_ENV);
        match self {
            Self::GpuAdapter => classify_gpu_adapter(
                cached_gpu_device(adapter).map(|device| report_adapter(&device)),
            ),
            Self::VulkanAv1Decoder => require_av1_decode(
                av1_requirement.as_deref(),
                vulkan_av1_decoder_preflight(adapter),
            ),
            Self::AppleHardwareAv1Decoder => require_av1_decode(
                av1_requirement.as_deref(),
                classify_apple_av1_hardware_decoder(probe_apple_av1_hardware_decoder()),
            ),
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

/// A host that sets `ACACIA_REQUIRE_AV1_DECODE=1` is meant to decode AV1 in
/// hardware, so there an AV1 decoder probe that finds none fails instead of
/// leaving its optional steps unavailable.
fn require_av1_decode(
    requirement: Option<&OsStr>,
    preflight: CapabilityPreflight,
) -> CapabilityPreflight {
    match (requirement, preflight) {
        (None, preflight) => preflight,
        (Some(value), preflight) if value == "0" => preflight,
        (Some(value), CapabilityPreflight::Unavailable(reason)) if value == "1" => {
            CapabilityPreflight::Failed(format!("{REQUIRE_AV1_DECODE_ENV}=1 but {reason}"))
        }
        (Some(value), preflight) if value == "1" => preflight,
        (Some(value), _) => CapabilityPreflight::Failed(format!(
            "{REQUIRE_AV1_DECODE_ENV} must be unset, '0', or '1', but was {:?}",
            value.to_string_lossy()
        )),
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
            .get_or_init(|| probe_gpu_adapter("hardware", GraphicsConfig::default()))
            .clone(),
        Some("software") => SOFTWARE_GPU_DEVICE_PREFLIGHT
            .get_or_init(|| probe_gpu_adapter("software", GraphicsConfig::default()))
            .clone(),
        Some("any") => ANY_GPU_DEVICE_PREFLIGHT
            .get_or_init(|| probe_gpu_adapter("any", GraphicsConfig::default()))
            .clone(),
        _ => Err(GpuProbeFailure::new(
            GpuProbeFailureClass::InitializationFailed,
            "required GPU step has no valid adapter policy",
        )),
    }
}

/// Prints the adapter a device opened on. The probe's output lands in the
/// step log, so a GPU step's failure names the adapter it ran on.
fn report_adapter(device: &GpuDevice) {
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
}

/// The Vulkan AV1 decoder's answer for the adapter the step's tests open: the
/// native Vulkan backend's device, which the decoder borrows.
#[cfg(any(target_os = "linux", target_os = "windows"))]
fn vulkan_av1_decoder_preflight(adapter: Option<&str>) -> CapabilityPreflight {
    use acacia_video::{DecodeBackend, DecodeRequest, VideoCodec, VideoContainer};

    let Some(adapter @ ("hardware" | "software" | "any")) = adapter else {
        return classify_vulkan_av1_decoder(Err(GpuProbeFailure::new(
            GpuProbeFailureClass::InitializationFailed,
            "required GPU step has no valid adapter policy",
        )));
    };
    let config = GraphicsConfig {
        backend: acacia_gpu::GraphicsBackendPreference::Native,
        ..GraphicsConfig::default()
    };
    classify_vulkan_av1_decoder(probe_gpu_adapter(adapter, config).map(|device| {
        report_adapter(&device);
        // Unknown dimensions ask about the device alone, not a clip's size.
        acacia_video_vulkan::VulkanBackend::new(&device).probe(&DecodeRequest::new(
            VideoCodec::Av1,
            VideoContainer::WebM,
            0,
            0,
        ))
    }))
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
fn vulkan_av1_decoder_preflight(_adapter: Option<&str>) -> CapabilityPreflight {
    CapabilityPreflight::Unavailable(
        "required vulkan-av1-decoder capability is unavailable: the Vulkan AV1 decoder builds \
         for Linux and Windows only"
            .to_string(),
    )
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

fn probe_gpu_adapter(
    adapter: &str,
    mut config: GraphicsConfig,
) -> Result<GpuDevice, GpuProbeFailure> {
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

/// A device the decoder declines leaves the capability unavailable. Any other
/// refusal of the probe's AV1 request is the probe asking wrongly.
#[cfg(any(target_os = "linux", target_os = "windows"))]
fn classify_vulkan_av1_decoder(
    result: Result<Result<(), acacia_video::Unsupported>, GpuProbeFailure>,
) -> CapabilityPreflight {
    match result {
        Ok(Ok(())) => CapabilityPreflight::Ready,
        Ok(Err(acacia_video::Unsupported::NoDeviceSupport(reason))) => {
            CapabilityPreflight::Unavailable(format!(
                "required vulkan-av1-decoder capability is unavailable: the Vulkan AV1 decoder \
                 declined the adapter: {reason}"
            ))
        }
        Ok(Err(other)) => CapabilityPreflight::Failed(format!(
            "vulkan-av1-decoder capability preflight failed: the Vulkan AV1 decoder refused the \
             probe's AV1 Main 8-bit 4:2:0 request: {other}"
        )),
        Err(failure) if failure.class == GpuProbeFailureClass::AdapterUnavailable => {
            CapabilityPreflight::Unavailable(format!(
                "required vulkan-av1-decoder capability is unavailable: {}",
                gpu_failure_detail(&failure)
            ))
        }
        Err(failure) => CapabilityPreflight::Failed(format!(
            "vulkan-av1-decoder capability preflight failed: {}",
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
