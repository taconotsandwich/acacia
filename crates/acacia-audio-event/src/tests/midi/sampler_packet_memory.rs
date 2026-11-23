use super::*;
use acacia_audio_core::{AudioMemory, AudioMemoryCategory};
use acacia_audio_mixer::{MidiQueueOptions, midi::message::MidiMessage};
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

fn packet(
    memory: &AudioMemory,
    bytes: &[u8],
    at: u64,
) -> acacia_audio_mixer::midi::sampler::queue::Packet {
    acacia_audio_mixer::midi::sampler::queue::Packet::new(
        MidiMessage::new(bytes).unwrap(),
        at.into(),
        memory,
    )
    .unwrap()
}

#[test]
fn sampler_message_budget_survives_dispatch_clear_and_deferred_retirement() {
    let memory = AudioMemory::default();
    let mut queue = acacia_audio_mixer::midi::sampler::queue::Queue::new(
        MidiQueueOptions {
            capacity: 1,
            max_bytes: 32,
        },
        &memory,
    )
    .unwrap();
    let baseline = memory.usage(None).reserved_bytes;
    let first = packet(&memory, &[0xf0, 1, 2, 3, 4, 5, 6, 0xf7], 0);
    assert_eq!(memory.usage(None).reserved_bytes, baseline + 8);
    let operations = measure_memory_operations(|| {
        assert!(queue.push(first).unwrap().is_none());
        queue.dispatch(0, |bytes| assert_eq!(bytes.len(), 8));
        queue.clear();
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(queue.pending, 0);
    assert_eq!(memory.usage(None).reserved_bytes, baseline + 8);
    memory
        .set_limit(Some(AudioMemoryCategory::Dsp), baseline + 8)
        .unwrap();
    assert!(matches!(
        acacia_audio_mixer::midi::sampler::queue::Packet::new(
            MidiMessage::new(&[0x90, 60, 127]).unwrap(),
            1.into(),
            &memory
        ),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, baseline + 8);
    memory
        .set_limit(Some(AudioMemoryCategory::Dsp), baseline + 11)
        .unwrap();
    let second = packet(&memory, &[0x90, 60, 127], 1);
    let mut retired = None;
    let operations = measure_memory_operations(|| retired = queue.push(second).unwrap());
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, baseline + 11);
    drop(retired);
    assert_eq!(memory.usage(None).reserved_bytes, baseline + 3);
    drop(queue);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn sampler_rejected_packet_keeps_its_reservation_until_control_thread_drop() {
    let memory = AudioMemory::default();
    let mut queue = acacia_audio_mixer::midi::sampler::queue::Queue::new(
        MidiQueueOptions {
            capacity: 1,
            max_bytes: 3,
        },
        &memory,
    )
    .unwrap();
    let first = packet(&memory, &[0x90, 60, 127], 10);
    let second = packet(&memory, &[0x90, 61, 127], 10);
    let before = memory.usage(None).reserved_bytes;
    let mut rejected = None;
    let operations = measure_memory_operations(|| {
        assert!(queue.push(first).unwrap().is_none());
        rejected = Some(queue.push(second).unwrap_err());
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, before);
    assert_eq!(queue.pending, 1);
    assert_eq!(queue.rejected, 1);
    drop(rejected);
    assert_eq!(memory.usage(None).reserved_bytes, before - 3);
    drop(queue);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn sampler_replay_queue_admits_each_payload_and_releases_partial_failure() {
    let options = MidiSamplerOptions {
        max_voices: 1,
        queue: MidiQueueOptions {
            capacity: 2,
            max_bytes: 6,
        },
        max_message_bytes: 3,
        ..Default::default()
    };
    let source_memory = AudioMemory::default();
    let mut source =
        acacia_audio_mixer::midi::sampler::queue::Queue::new(options.queue, &source_memory)
            .unwrap();
    assert!(
        source
            .push(packet(&source_memory, &[0x90, 60, 127], 10))
            .unwrap()
            .is_none()
    );
    assert!(
        source
            .push(packet(&source_memory, &[0x90, 61, 127], 11))
            .unwrap()
            .is_none()
    );
    let captured = serde_json::to_value(source.recorded()).unwrap();
    for extra in [5, 6] {
        let memory = AudioMemory::default();
        let mut destination =
            acacia_audio_mixer::midi::sampler::queue::Queue::new(options.queue, &memory).unwrap();
        let baseline = memory.usage(None).reserved_bytes;
        memory
            .set_limit(None, baseline + 2 * size_of::<u64>() as u64 + extra)
            .unwrap();
        let recorded: acacia_audio_mixer::midi::sampler::queue::recording::RecordedQueue =
            serde_json::from_value(captured.clone()).unwrap();
        let mut schedule = acacia_audio_mixer::clock::deadline::recording::ReplaySchedule::new(
            std::sync::Arc::new(acacia_audio_mixer::clock::DspClock::new(100)),
            &acacia_audio_core::AudioMemory::default(),
        );
        let result = recorded.restore(&mut destination, options, &mut schedule, &memory);
        if extra == 5 {
            assert!(matches!(result, Err(AudioError::MemoryBudget { .. })));
            assert_eq!(memory.usage(None).reserved_bytes, baseline + 3);
        } else {
            result.unwrap();
            assert_eq!(memory.usage(None).reserved_bytes, baseline + 6);
            let operations = measure_memory_operations(|| destination.dispatch(11, |_| {}));
            assert_eq!((operations.allocations, operations.deallocations), (0, 0));
            assert_eq!(memory.usage(None).reserved_bytes, baseline + 6);
        }
        drop(destination);
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
}
