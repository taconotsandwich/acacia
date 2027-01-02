use acacia_audio_core::engine::RawId as _;
use acacia_audio_mixer::input::types::AudioInputOptions;

use super::*;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

fn attach(input: &mut AudioInput) -> (CaptureWriter, AudioInputSession) {
    let (writer, reader) = ring(16, 1, &clock(48_000));
    let session = AudioInputSession::new(
        SessionState::from_capture(None, reader, format(48_000, 1, 48_000, 1)).unwrap(),
        Arc::clone(&input.retired),
    );
    input.track(&session);
    (writer, session)
}

#[test]
fn failed_open_preserves_live_sessions_and_dropping_an_owner_closes_only_its_capture() {
    let mut input = AudioInput::default();
    let (mut writer, session) = attach(&mut input);
    let (_, other) = attach(&mut input);
    let weak = Arc::downgrade(&session.state);
    assert!(
        input
            .open(
                &AudioInputOptions {
                    channels: 65,
                    ..Default::default()
                },
                &AudioClock::from_dsp(clock(48_000)),
                &acacia_audio_core::AudioMemory::default()
            )
            .is_err()
    );
    assert!(session.is_capturing());
    drop(session);
    assert!(weak.upgrade().is_none());
    let operations = measure_memory_operations(|| writer.write(&[0.5; 4]));
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    assert!(other.is_capturing());
    drop(input);
    assert!(!other.is_capturing());
}

use crate::input::session::SessionState;

struct StubMonitorHost {
    config: acacia_audio_mixer::config::AudioMixerSettings,
    output_format: Option<crate::AudioOutputFormat>,
    memory: acacia_audio_core::AudioMemory,
    consumers: Vec<acacia_audio_voice::voice::stream::StreamingVoiceConsumer>,
}

impl crate::input::MonitorHost for StubMonitorHost {
    fn runtime_config(&self) -> &acacia_audio_mixer::config::AudioMixerSettings {
        &self.config
    }

    fn output_format(&self) -> Option<&crate::AudioOutputFormat> {
        self.output_format.as_ref()
    }

    fn memory(&self) -> acacia_audio_core::AudioMemory {
        self.memory.clone()
    }

    fn play_stream(
        &mut self,
        stream: acacia_audio_voice::voice::stream::StreamingVoiceConsumer,
        _play: crate::input::StreamPlay,
    ) -> Result<
        (
            acacia_audio_core::AudioVoiceId,
            acacia_audio_voice::voice::monitor::AudioVoiceMonitor,
        ),
        AudioError,
    > {
        self.consumers.push(stream);
        Ok((
            acacia_audio_core::AudioVoiceId::from_raw(self.consumers.len() as u32),
            Default::default(),
        ))
    }

    fn voice_state(
        &self,
        _voice: acacia_audio_core::AudioVoiceId,
    ) -> acacia_audio_voice::voice::source::AudioPlaybackState {
        acacia_audio_voice::voice::source::AudioPlaybackState::Playing
    }

    fn stop(
        &mut self,
        _voice: acacia_audio_core::AudioVoiceId,
        _fade: acacia_audio_clock::AudioFade,
    ) -> Result<(), AudioError> {
        Ok(())
    }
}

#[test]
fn stereo_input_conversion_reads_exact_interleaved_frames() {
    let clock = clock(48_000);
    let (mut writer, reader) = ring(32, 1, &clock);
    let mut session = AudioInputSession::with_capture(reader, format(48_000, 1, 48_000, 2)).unwrap();
    writer.write(&[0.25, -0.5, 0.75, -0.25]);
    let mut out = [0.0; 8];
    let read = session.read(&mut out).unwrap();
    assert_eq!(read.frames, 4);
    assert_eq!(out, [0.25, 0.25, -0.5, -0.5, 0.75, 0.75, -0.25, -0.25]);
}

#[test]
fn drift_monitor_raises_latency_floor_to_cover_output_block_across_sample_rates() {
    let clock = clock(96_000);
    let (_writer, reader) = ring(256, 1, &clock);
    let mut session = AudioInputSession::with_capture(reader, format(96_000, 1, 96_000, 1)).unwrap();
    let mut host = StubMonitorHost {
        config: acacia_audio_mixer::config::AudioMixerSettings {
            sample_rate: 48_000,
            buffer_size: 4096,
            ..Default::default()
        },
        output_format: None,
        memory: acacia_audio_core::AudioMemory::default(),
        consumers: Vec::new(),
    };
    let options = crate::input::AudioInputMonitorOptions {
        latency_ms: 1,
        drift: Some(Default::default()),
        ..Default::default()
    };
    crate::engine::monitor_input(&mut session, &mut host, &options).unwrap();
    let drift = session.monitor_drift().unwrap();
    assert!(
        drift.target_frames >= 8192,
        "expected monitor target_frames >= 8192 for 4096-frame 48kHz output block at 96kHz capture, got {}",
        drift.target_frames
    );
}

#[test]
fn tracking_a_new_session_prunes_dropped_sessions() {
    let mut input = AudioInput::default();
    let (_first_writer, first) = attach(&mut input);
    assert_eq!(input.sessions.len(), 1);
    drop(first);

    let (_second_writer, second) = attach(&mut input);
    assert_eq!(input.sessions.len(), 1);
    assert_eq!(input.sessions[0].0, second.id());
}

#[test]
fn converter_pops_exact_consumed_timestamp_block_before_next_block() {
    let clock = clock(48_000);
    let (mut writer, reader) = ring(32, 1, &clock);
    let mut session = AudioInputSession::with_capture(reader, format(48_000, 1, 48_000, 2)).unwrap();

    writer.write(&[0.25, 0.5, 0.75, -0.25]);
    clock.advance(1000);
    writer.write(&[0.125, -0.125, 0.375, -0.375]);

    let mut out = [0.0; 8];
    let first = session.read(&mut out).unwrap();
    assert_eq!(first.frames, 4);
    assert_eq!(first.dsp_sample, 0);

    let second = session.read(&mut out).unwrap();
    assert_eq!(second.frames, 4);
    assert_eq!(second.dsp_sample, 1000);
}

#[test]
fn synthetic_microphone_loss_closes_session_and_notifies_input_watch() {
    let mut input = AudioInput::default();
    let microphone = crate::input::testing::SyntheticMicrophone::new(acacia_audio_core::AudioInputPermission::Granted);
    input.attach_microphone(microphone.clone());
    let session = input
        .open(
            &AudioInputOptions::default(),
            &AudioClock::from_dsp(clock(48_000)),
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap();
    let id = session.id();
    microphone.lose("unplugged");

    let mut lost = Vec::new();
    assert_eq!(
        crate::engine::watch_input(&mut input, |session_id| lost.push(session_id)),
        None
    );
    assert_eq!(lost, vec![id]);
    assert!(!session.is_capturing());
    assert_eq!(session.error().as_deref(), Some("unplugged"));
}
