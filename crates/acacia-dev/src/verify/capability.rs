use std::{collections::BTreeMap, ffi::OsString, path::Path, process::Command, sync::OnceLock};

use acacia_gpu::{
    test_helpers::{GpuProbeFailure, GpuProbeFailureClass},
    DeviceClass, GpuDevice, GpuError, SoftwareAdapterPolicy, VideoDecodeProfile,
};

use crate::ui_session::ui_session_unavailable;

use super::{
    artifact::snapshot_artifact_digests,
    evidence::current_host_triple,
    report::StepOutcome,
    step::{Step, StepKind},
    step_support::host_unavailable,
};

#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "hardware video steps do not construct their capability contracts yet"
    )
)]
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum RequiredCapabilityKind {
    GpuAdapter,
    Av1VideoDecodeQueue,
    AppleHardwareAv1Decoder,
    BrowserRunner,
    AudioOutputDevice,
    MetalToolchain,
    LinuxKdeGui,
    MacOsGui,
    MacOsCodesignHdiutil,
    UnixTar,
    LinuxX86_64Host,
    LinuxNetworkIsolation,
    PackedPlayerHost,
}

impl RequiredCapabilityKind {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::GpuAdapter => "gpu-adapter",
            Self::Av1VideoDecodeQueue => "av1-video-decode-queue",
            Self::AppleHardwareAv1Decoder => "apple-hardware-av1-decoder",
            Self::BrowserRunner => "browser-runner",
            Self::AudioOutputDevice => "audio-output-device",
            Self::MetalToolchain => "metal-toolchain",
            Self::LinuxKdeGui => "linux-kde-gui",
            Self::MacOsGui => "macos-gui",
            Self::MacOsCodesignHdiutil => "macos-codesign-hdiutil",
            Self::UnixTar => "unix-tar",
            Self::LinuxX86_64Host => "linux-x86_64-host",
            Self::LinuxNetworkIsolation => "linux-network-isolation",
            Self::PackedPlayerHost => "packed-player-host",
        }
    }

    pub(crate) const fn uses_gpu_device(self) -> bool {
        matches!(self, Self::GpuAdapter | Self::Av1VideoDecodeQueue)
    }
}

#[derive(Debug, Eq, PartialEq)]
enum CapabilityPreflight {
    Ready,
    Unavailable(String),
    Failed(String),
}

struct CapabilityProbes<
    GpuProbe,
    NetworkProbe,
    Av1VideoDecodeProbe,
    AppleAv1HardwareDecodeProbe,
    AudioOutputProbe,
> {
    gpu: GpuProbe,
    network: NetworkProbe,
    av1_video_decode: Av1VideoDecodeProbe,
    apple_av1_hardware_decode: AppleAv1HardwareDecodeProbe,
    audio_output: AudioOutputProbe,
}

static HARDWARE_GPU_DEVICE_PREFLIGHT: OnceLock<Result<GpuDevice, GpuProbeFailure>> =
    OnceLock::new();
static SOFTWARE_GPU_DEVICE_PREFLIGHT: OnceLock<Result<GpuDevice, GpuProbeFailure>> =
    OnceLock::new();
static LINUX_NETWORK_ISOLATION_PREFLIGHT: OnceLock<Result<(), String>> = OnceLock::new();
const ACCEPTANCE_TARGET_ENV: &str = "ACACIA_ACCEPTANCE_TARGET";
const ANDROID_DEVICE_ID_ENV: &str = "ACACIA_ACCEPTANCE_ANDROID_DEVICE_ID";
const IOS_DEVICE_ID_ENV: &str = "ACACIA_ACCEPTANCE_IOS_DEVICE_ID";
const WINDOWS_DEVICE_ID_ENV: &str = "ACACIA_ACCEPTANCE_WINDOWS_DEVICE_ID";
const BROWSER_RUNNER_PATH_ENV: &str = "ACACIA_ACCEPTANCE_BROWSER_RUNNER_PATH";

impl CapabilityPreflight {
    fn into_outcome(self) -> Option<StepOutcome> {
        match self {
            Self::Ready => None,
            Self::Unavailable(reason) => Some(StepOutcome::Unavailable(reason)),
            Self::Failed(reason) => Some(StepOutcome::Failed(reason)),
        }
    }
}

impl Step {
    pub(crate) fn unavailable_reason(&self) -> Option<String> {
        match self.kind {
            StepKind::Command => None,
            StepKind::HostRequired(platform) => host_unavailable(platform),
            StepKind::UiSessionRequired(platform) => ui_session_unavailable(platform),
        }
    }

    pub(super) fn validate_required_artifacts_and_capability(
        &self,
        root: &Path,
    ) -> Result<BTreeMap<String, String>, StepOutcome> {
        self.validate_required_artifacts_and_capability_with(
            root,
            self.capability_probes(),
            std::env::var_os,
        )
    }

    pub(super) fn capability_outcome(&self) -> Option<StepOutcome> {
        self.capability_outcome_with(self.capability_probes(), std::env::var_os)
    }

    #[expect(
        clippy::type_complexity,
        reason = "the probes are closures, which a type alias cannot name"
    )]
    fn capability_probes(
        &self,
    ) -> CapabilityProbes<
        impl FnOnce() -> Result<(), GpuProbeFailure> + '_,
        impl FnOnce() -> Result<(), String>,
        impl FnOnce() -> Result<Option<bool>, GpuProbeFailure> + '_,
        impl FnOnce() -> Option<bool>,
        impl FnOnce() -> Result<(), String>,
    > {
        CapabilityProbes {
            gpu: || cached_gpu_device(self).map(drop),
            network: cached_network_isolation_probe,
            av1_video_decode: || {
                cached_gpu_device(self).and_then(|device| {
                    device
                        .video_decode_profile_support(VideoDecodeProfile::Av1Main8Bit420)
                        .map_err(GpuProbeFailure::from)
                })
            },
            apple_av1_hardware_decode: probe_apple_av1_hardware_decoder,
            audio_output: acacia_audio::probe_default_audio_output_device,
        }
    }

    fn validate_required_artifacts_and_capability_with<
        GpuProbe,
        NetworkProbe,
        Av1VideoDecodeProbe,
        AppleAv1HardwareDecodeProbe,
        AudioOutputProbe,
    >(
        &self,
        root: &Path,
        probes: CapabilityProbes<
            GpuProbe,
            NetworkProbe,
            Av1VideoDecodeProbe,
            AppleAv1HardwareDecodeProbe,
            AudioOutputProbe,
        >,
        environment: impl FnMut(&'static str) -> Option<OsString>,
    ) -> Result<BTreeMap<String, String>, StepOutcome>
    where
        GpuProbe: FnOnce() -> Result<(), GpuProbeFailure>,
        NetworkProbe: FnOnce() -> Result<(), String>,
        Av1VideoDecodeProbe: FnOnce() -> Result<Option<bool>, GpuProbeFailure>,
        AppleAv1HardwareDecodeProbe: FnOnce() -> Option<bool>,
        AudioOutputProbe: FnOnce() -> Result<(), String>,
    {
        let digests =
            snapshot_artifact_digests(root, &self.required_artifacts).map_err(|reason| {
                StepOutcome::Failed(format!("required artifact is invalid: {reason}"))
            })?;
        self.capability_outcome_with(probes, environment)
            .map_or(Ok(digests), Err)
    }

    fn capability_outcome_with<
        GpuProbe,
        NetworkProbe,
        Av1VideoDecodeProbe,
        AppleAv1HardwareDecodeProbe,
        AudioOutputProbe,
    >(
        &self,
        probes: CapabilityProbes<
            GpuProbe,
            NetworkProbe,
            Av1VideoDecodeProbe,
            AppleAv1HardwareDecodeProbe,
            AudioOutputProbe,
        >,
        mut environment: impl FnMut(&'static str) -> Option<OsString>,
    ) -> Option<StepOutcome>
    where
        GpuProbe: FnOnce() -> Result<(), GpuProbeFailure>,
        NetworkProbe: FnOnce() -> Result<(), String>,
        Av1VideoDecodeProbe: FnOnce() -> Result<Option<bool>, GpuProbeFailure>,
        AppleAv1HardwareDecodeProbe: FnOnce() -> Option<bool>,
        AudioOutputProbe: FnOnce() -> Result<(), String>,
    {
        if let Some(capability) = self.evidence_policy.required_capability() {
            let CapabilityProbes {
                gpu,
                network,
                av1_video_decode,
                apple_av1_hardware_decode,
                audio_output,
            } = probes;
            let outcome = preflight_with(
                capability,
                gpu,
                network,
                av1_video_decode,
                apple_av1_hardware_decode,
                audio_output,
                &mut environment,
            )
            .into_outcome();
            if outcome.is_some() {
                return outcome;
            }
        }
        // The verifier claims ACACIA_REQUIRE_TARGET_DEVICE to the acceptance
        // harness, so it first checks for the target's device; step wiring
        // supplies the runner, and an absent device is unavailable rather
        // than failed.
        if self.requires_target_device() {
            let target = self
                .env
                .iter()
                .find(|(key, _)| *key == ACCEPTANCE_TARGET_ENV)
                .map(|(_, value)| *value);
            return preflight_target_device(target, &mut environment).into_outcome();
        }
        None
    }
}

fn preflight_browser_runner(
    environment: &mut impl FnMut(&'static str) -> Option<OsString>,
) -> CapabilityPreflight {
    match environment(BROWSER_RUNNER_PATH_ENV) {
        None => CapabilityPreflight::Unavailable(format!(
            "required browser-runner capability is unavailable: {BROWSER_RUNNER_PATH_ENV} is not \
             configured"
        )),
        Some(path) if path.as_os_str().is_empty() => CapabilityPreflight::Failed(format!(
            "browser-runner capability preflight failed: {BROWSER_RUNNER_PATH_ENV} is empty"
        )),
        Some(_) => CapabilityPreflight::Ready,
    }
}

fn preflight_target_device(
    target: Option<&str>,
    environment: &mut impl FnMut(&'static str) -> Option<OsString>,
) -> CapabilityPreflight {
    let (variable, setup) = match target {
        Some("android") => (
            ANDROID_DEVICE_ID_ENV,
            "; boot an Android emulator and export its adb serial (on Linux: \
             containers/android/run up, then run inside containers/fedora/run)",
        ),
        Some("ios") => (
            IOS_DEVICE_ID_ENV,
            "; boot an iOS simulator and export its UDID",
        ),
        Some("windows") => (WINDOWS_DEVICE_ID_ENV, ""),
        Some(other) => {
            return CapabilityPreflight::Failed(format!(
                "target-device capability preflight failed: {ACCEPTANCE_TARGET_ENV} `{other}` \
                 names no target device"
            ));
        }
        None => {
            return CapabilityPreflight::Failed(format!(
                "target-device capability preflight failed: the step sets no \
                 {ACCEPTANCE_TARGET_ENV}"
            ));
        }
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

fn cached_gpu_device(step: &Step) -> Result<GpuDevice, GpuProbeFailure> {
    match step
        .env
        .iter()
        .find(|(key, _)| *key == "ACACIA_GPU_TEST_ADAPTER")
        .map(|(_, value)| *value)
    {
        Some("hardware") => HARDWARE_GPU_DEVICE_PREFLIGHT
            .get_or_init(|| probe_gpu_adapter("hardware"))
            .clone(),
        Some("software") => SOFTWARE_GPU_DEVICE_PREFLIGHT
            .get_or_init(|| probe_gpu_adapter("software"))
            .clone(),
        _ => Err(GpuProbeFailure::new(
            GpuProbeFailureClass::InitializationFailed,
            "required GPU step has no valid adapter policy",
        )),
    }
}

fn cached_network_isolation_probe() -> Result<(), String> {
    LINUX_NETWORK_ISOLATION_PREFLIGHT
        .get_or_init(probe_network_isolation)
        .clone()
}

fn preflight_with(
    capability: RequiredCapabilityKind,
    gpu_probe: impl FnOnce() -> Result<(), GpuProbeFailure>,
    network_probe: impl FnOnce() -> Result<(), String>,
    av1_video_decode_probe: impl FnOnce() -> Result<Option<bool>, GpuProbeFailure>,
    apple_av1_hardware_decode_probe: impl FnOnce() -> Option<bool>,
    audio_output_probe: impl FnOnce() -> Result<(), String>,
    environment: &mut impl FnMut(&'static str) -> Option<OsString>,
) -> CapabilityPreflight {
    match capability {
        RequiredCapabilityKind::GpuAdapter => classify_gpu_adapter(gpu_probe()),
        RequiredCapabilityKind::LinuxNetworkIsolation => {
            classify_network_isolation(network_probe())
        }
        RequiredCapabilityKind::Av1VideoDecodeQueue => {
            classify_av1_video_decode_queue(av1_video_decode_probe())
        }
        RequiredCapabilityKind::AppleHardwareAv1Decoder => {
            classify_apple_av1_hardware_decoder(apple_av1_hardware_decode_probe())
        }
        RequiredCapabilityKind::BrowserRunner => preflight_browser_runner(environment),
        RequiredCapabilityKind::PackedPlayerHost => packed_player_host_preflight(),
        RequiredCapabilityKind::AudioOutputDevice => {
            classify_audio_output_device(audio_output_probe())
        }
        RequiredCapabilityKind::MetalToolchain
        | RequiredCapabilityKind::LinuxKdeGui
        | RequiredCapabilityKind::MacOsGui
        | RequiredCapabilityKind::MacOsCodesignHdiutil
        | RequiredCapabilityKind::UnixTar
        | RequiredCapabilityKind::LinuxX86_64Host => CapabilityPreflight::Ready,
    }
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

    match current_host {
        Some(MACOS | LINUX) => CapabilityPreflight::Ready,
        Some(current) => CapabilityPreflight::Unavailable(format!(
            "required packed-player-host capability is unavailable: wanted the {MACOS} or \
             {LINUX} platform row; current host is {current}"
        )),
        None => CapabilityPreflight::Unavailable(format!(
            "required packed-player-host capability is unavailable: wanted the {MACOS} or \
             {LINUX} platform row; current host is {} {}",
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
        _ => unreachable!("validated GPU adapter policy"),
    };
    config.adapter.software = expected;
    GpuDevice::new_with_config(&config)
        .and_then(|device| {
            let selected = device.adapter_info().device_class;
            let valid = match expected {
                SoftwareAdapterPolicy::Forbid => selected != DeviceClass::Software,
                SoftwareAdapterPolicy::Require => selected == DeviceClass::Software,
            };
            if valid {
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
#[path = "../tests/verify/capability/mod.rs"]
mod tests;
