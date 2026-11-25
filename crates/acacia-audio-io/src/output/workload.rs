use std::sync::Arc;

use crate::{AudioOutputFormat, runtime_control::AudioRuntimeControl};
use acacia_audio_core::VoiceId;
use acacia_audio_mixer::{
    command::AudioCommand, command::VoiceStart, config::AudioConfig, state::AudioCommandSender,
};
use acacia_audio_voice::stream::diagnostics::{AudioDiagnostics, AudioDiagnosticsSnapshot};
use acacia_audio_voice::voice::source::VoiceSource;

#[cfg(feature = "benchmarks")]
pub struct DeviceCycle {
    pub cycle: usize,
    pub requested_buffer_frames: u32,
    pub sample_rate: u32,
    pub command_lead_samples: u64,
    pub format: Option<AudioOutputFormat>,
    pub diagnostics: AudioDiagnosticsSnapshot,
}

#[cfg(feature = "benchmarks")]
impl DeviceCycle {
    pub fn command_lead_nanoseconds(&self) -> f64 {
        self.command_lead_samples as f64 * 1e9 / f64::from(self.sample_rate)
    }

    pub fn two_buffer_limit_nanoseconds(&self) -> f64 {
        f64::from(self.requested_buffer_frames) * 2.0 * 1e9 / f64::from(self.sample_rate)
    }
}

#[cfg(test)]
pub(crate) fn smoke_device_ownership() {
    check_device_cycles(512, |_, _, _, _, _, _| {});
}

#[cfg(feature = "benchmarks")]
pub fn instrument_output_deadlines() -> Vec<DeviceCycle> {
    let mut measurements = Vec::with_capacity(3);
    check_device_cycles(
        256,
        |cycle, requested_buffer_frames, sample_rate, command_lead_samples, format, diagnostics| {
            measurements.push(DeviceCycle {
                cycle,
                requested_buffer_frames,
                sample_rate,
                command_lead_samples,
                format,
                diagnostics,
            });
        },
    );
    measurements
}

fn check_device_cycles(
    buffer_size: u32,
    mut observed: impl FnMut(usize, u32, u32, u64, Option<AudioOutputFormat>, AudioDiagnosticsSnapshot),
) {
    for cycle in 0..3 {
        let config = AudioConfig {
            buffer_size,
            physical_voices: 2,
            ..Default::default()
        };
        let diagnostics = AudioDiagnostics::default();
        let control = AudioRuntimeControl::new(Default::default());
        let generation = control.begin_generation();
        let (owner, resources) =
            crate::output::open_output(&config, diagnostics.clone(), control, None)
                .expect("open the default device on its owner thread");
        let samples: Arc<[f32]> = vec![0.0; 96_000].into();
        let weak = Arc::downgrade(&samples);
        let monitor = acacia_audio_voice::voice::monitor::VoiceMonitor::default();
        let submitted = resources.clock.current_samples();
        acacia_audio_mixer::state::command_sink::send_uncaptured(
            &AudioCommandSender::Runtime(resources.commands.clone()),
            None,
            generation,
            AudioCommand::PlayVoice {
                voice_id: VoiceId(1),
                source: VoiceSource::Buffer,
                clip_data: samples,
                clip_sample_rate: 48_000,
                clip_channels: 1,
                start: VoiceStart {
                    monitor: Some(monitor.clone()),
                    ..Default::default()
                },
            },
        )
        .unwrap();

        crate::workloads::wait::wait_until("output did not consume the play command", None, || {
            ((resources.clock.current_samples() != 0)
                && (monitor.read().state
                    == acacia_audio_voice::voice::monitor::PlaybackState::Playing))
                .then_some(())
        });
        assert!(resources.clock.current_samples() > 0);
        assert_eq!(
            monitor.read().state,
            acacia_audio_voice::voice::monitor::PlaybackState::Playing
        );
        let latency = monitor.read().dsp_sample.saturating_sub(submitted);
        drop(owner);
        let stopped = resources.clock.current_samples();

        crate::workloads::wait::wait_until(
            "output shutdown retained the active clip",
            None,
            || (weak.upgrade().is_none()).then_some(()),
        );
        assert_eq!(resources.clock.current_samples(), stopped);
        assert!(
            weak.upgrade().is_none(),
            "shutdown must release the active clip"
        );
        let snapshot = diagnostics.snapshot();
        eprintln!(
            "device cycle {cycle}: requested {buffer_size} frames, {} Hz, {stopped} samples, command lead {latency} samples, {snapshot:?}",
            resources.clock.sample_rate(),
        );
        observed(
            cycle,
            buffer_size,
            resources.clock.sample_rate(),
            latency,
            resources.format,
            snapshot,
        );
    }
}
