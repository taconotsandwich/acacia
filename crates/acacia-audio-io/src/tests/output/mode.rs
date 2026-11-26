use super::*;
use acacia_audio_mixer::AudioOutputMode;
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer::command::VoiceStart;
use acacia_audio_mixer::state::RuntimeAudioCommand;
use acacia_audio_voice::voice::source::VoiceSource;

fn access() -> (Arc<OutputAccess>, convert::FormatAdapter) {
    let (producer, consumer, sender, control, clock) = bridge();
    sender
        .try_send(RuntimeAudioCommand {
            generation: control.current_generation(),
            command: AudioCommand::PlayVoice {
                voice_id: VoiceId(1),
                source: VoiceSource::Buffer,
                clip_data: (0..512).map(|frame| frame as f32).collect(),
                clip_sample_rate: 48_000,
                clip_channels: 1,
                start: VoiceStart::default(),
            },
        })
        .unwrap();
    let adapter = convert::FormatAdapter::new(
        consumer.format,
        consumer.format,
        &consumer.mix_layout,
        &consumer.memory,
    )
    .unwrap();
    consumer.activate(
        101,
        crate::session::Session::for_clock(&clock).device_epoch(),
    );
    let access = OutputAccess::new(producer, consumer, clock).unwrap();
    access.leave_manual();
    access.pump();
    (access, adapter)
}

#[test]
fn a_busy_producer_handoff_can_be_cancelled_without_losing_pcm() {
    let (access, mut adapter) = access();
    let held = access.producer.lock().unwrap();
    assert!(!access.enter_manual().unwrap());
    assert_eq!(access.mode(), AudioOutputMode::Realtime);
    let mut output = [1.0; 3];
    assert_eq!(access.consumer.render(101, &mut adapter, &mut output), 0);
    assert_eq!(output, [0.0; 3]);
    assert_eq!(access.clock.current_samples(), 0);
    access.cancel_manual_request();
    drop(held);
    access.consumer.render(101, &mut adapter, &mut output);
    assert_eq!(output, [0.0, 1.0, 2.0]);
    assert_eq!(access.clock.current_samples(), 3);
}

#[test]
fn a_busy_callback_delays_manual_ownership_and_never_blocks_the_request() {
    let (access, mut adapter) = access();
    let held = access.consumer.consumer.lock().unwrap();
    assert!(!access.enter_manual().unwrap());
    assert_eq!(access.mode(), AudioOutputMode::Realtime);
    drop(held);
    assert!(access.enter_manual().unwrap());
    assert_eq!(access.mode(), AudioOutputMode::Manual);
    let mut output = [1.0; 3];
    access.consumer.render(101, &mut adapter, &mut output);
    assert_eq!(output, [0.0; 3]);
    access.render_into(&mut output).unwrap();
    assert_eq!(output, [0.0, 1.0, 2.0]);
    assert_eq!(access.clock.current_samples(), 3);
}

#[test]
fn manual_round_trip_preserves_partial_blocks_and_the_realtime_callback_contract() {
    let (access, mut adapter) = access();
    access.consumer.render(101, &mut adapter, &mut [0.0; 3]);
    assert!(access.enter_manual().unwrap());
    let mut output = [0.0; 17];
    access.render_into(&mut output).unwrap();
    assert_eq!(output, std::array::from_fn(|frame| (frame + 3) as f32));
    assert_eq!(access.clock.current_samples(), 20);
    assert_eq!(access.clock.output_latency_frames(), 0);
    access.consumer.activate(
        102,
        crate::session::Session::for_clock(&access.clock).device_epoch(),
    );
    access.leave_manual();
    access.pump();
    let mut output = [0.0; 5];
    let memory = measure_memory_operations(|| {
        assert_eq!(access.consumer.render(102, &mut adapter, &mut output), 0);
    });
    assert_eq!((memory.allocations, memory.deallocations), (0, 0));
    assert_eq!(output, [20.0, 21.0, 22.0, 23.0, 24.0]);
    assert_eq!(access.clock.current_samples(), 25);
    assert!(access.render_into(&mut output).is_err());
    assert_eq!(output, [20.0, 21.0, 22.0, 23.0, 24.0]);
}

#[test]
fn output_control_refusal_releases_prepared_work_without_changing_clock_mode() {
    let (producer, consumer, _sender, control, clock) = bridge();
    let memory = control.memory.clone();
    let before = memory
        .usage(Some(acacia_audio_core::AudioMemoryCategory::Streams))
        .reserved_bytes;
    memory
        .set_limit(
            Some(acacia_audio_core::AudioMemoryCategory::Streams),
            before,
        )
        .unwrap();
    let callback = consumer.clone();
    assert!(!clock.manual_output());
    assert!(matches!(
        OutputAccess::new(producer, consumer, clock.clone()),
        Err(acacia_audio_core::AudioError::MemoryBudget { available: 0, .. })
    ));
    assert!(!clock.manual_output());
    assert!(memory.usage(None).reserved_bytes > 0);
    drop(callback);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn output_control_storage_remains_charged_until_the_last_owner_releases_it() {
    let (producer, consumer, _sender, control, clock) = bridge();
    let memory = control.memory.clone();
    let before = memory.usage(None).reserved_bytes;
    let access = OutputAccess::new(producer, consumer, clock).unwrap();
    let retained = access.clone();
    let bytes = memory.usage(None).reserved_bytes;
    assert_eq!(
        bytes - before,
        acacia_audio_core::memory::arc_storage_bytes::<OutputAccess>() as u64
    );
    drop(access);
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    drop(retained);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
