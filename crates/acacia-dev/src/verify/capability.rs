use std::{collections::BTreeMap, ffi::OsString, path::Path};

use acacia_gpu::test_helpers::GpuProbeFailure;

use crate::{
    probe::{
        av1_video_decode_support, cached_gpu_device, cached_network_isolation_probe,
        classify_apple_av1_hardware_decoder, classify_audio_output_device,
        classify_av1_video_decode_queue, classify_gpu_adapter, classify_network_isolation,
        packed_player_host_preflight, preflight_target_device, probe_apple_av1_hardware_decoder,
        CapabilityPreflight, ACCEPTANCE_TARGET_ENV, GPU_ADAPTER_ENV,
    },
    ui_session::ui_session_unavailable,
};

use super::{
    artifact::snapshot_artifact_digests,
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
            gpu: || cached_gpu_device(self.gpu_adapter()).map(drop),
            network: cached_network_isolation_probe,
            av1_video_decode: || av1_video_decode_support(self.gpu_adapter()),
            apple_av1_hardware_decode: probe_apple_av1_hardware_decoder,
            audio_output: acacia_audio::probe_default_audio_output_device,
        }
    }

    fn gpu_adapter(&self) -> Option<&'static str> {
        self.env
            .iter()
            .find(|(key, _)| *key == GPU_ADAPTER_ENV)
            .map(|(_, value)| *value)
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

#[cfg(test)]
#[path = "../tests/verify/capability/mod.rs"]
mod tests;
