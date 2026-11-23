use super::*;
use acacia_audio_core::AudioMemoryCategory;
use acacia_audio_mixer::config::AudioConfig;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

#[test]
fn input_budget_covers_storage_through_both_endpoint_lifetimes() {
    for (capacity, max_message_bytes) in [(1, 3), (128, 4096), (8, 65536)] {
        for reader_first in [false, true] {
            let (tx, _rx) = crossbeam_channel::bounded(4);
            let audio = AudioState::new(tx, &AudioConfig::default());
            let memory = audio.memory();
            let baseline = memory.usage(None).reserved_bytes;
            let mut endpoints = None;
            let allocations = measure_memory_operations(|| {
                endpoints = Some(
                    channel(
                        &audio,
                        MidiInputOptions {
                            capacity,
                            max_message_bytes,
                        },
                    )
                    .unwrap(),
                );
            });
            let retained = memory.usage(None).reserved_bytes;
            assert!(
                retained - baseline >= allocations.allocated_bytes - allocations.deallocated_bytes
            );
            let (mut producer, mut reader) = endpoints.unwrap();
            let allocations = measure_memory_operations(|| {
                producer.push(7, &[0x90, 60, 100]);
                assert_eq!(reader.next_message_bytes(), 3);
                let mut bytes = [0; 3];
                assert_eq!(
                    reader.read(&mut bytes).unwrap().unwrap().timestamp_micros,
                    7
                );
                assert_eq!(bytes, [0x90, 60, 100]);
            });
            assert_eq!((allocations.allocations, allocations.deallocations), (0, 0));
            if reader_first {
                drop(reader);
                assert_eq!(memory.usage(None).reserved_bytes, retained);
                drop(producer);
            } else {
                producer.push(8, &[0x90, 61, 100]);
                drop(producer);
                assert_eq!(memory.usage(None).reserved_bytes, retained);
                assert!(reader.status().closed);
                let mut bytes = [0; 3];
                assert_eq!(
                    reader.read(&mut bytes).unwrap().unwrap().timestamp_micros,
                    8
                );
                drop(reader);
            }
            assert_eq!(memory.usage(None).reserved_bytes, baseline);
        }
    }
}

#[test]
fn input_budget_rejection_allocates_nothing_and_preserves_existing_input() {
    let (tx, _rx) = crossbeam_channel::bounded(4);
    let audio = AudioState::new(tx, &AudioConfig::default());
    let memory = audio.memory();
    let options = MidiInputOptions {
        capacity: 4,
        max_message_bytes: 1024,
    };
    let (mut producer, mut reader) = channel(&audio, options).unwrap();
    for category in [None, Some(AudioMemoryCategory::Dsp)] {
        let retained = memory.usage(category).reserved_bytes;
        memory.set_limit(category, retained).unwrap();
        let allocations = measure_memory_operations(|| {
            assert!(matches!(
                channel(&audio, options),
                Err(AudioError::MemoryBudget { .. })
            ));
        });
        assert_eq!((allocations.allocations, allocations.deallocations), (0, 0));
        assert_eq!(memory.usage(category).reserved_bytes, retained);
        producer.push(1, &[0x90, 60, 127]);
        assert_eq!(reader.poll().unwrap().message.as_bytes(), [0x90, 60, 127]);
        memory.set_limit(category, u64::MAX).unwrap();
    }
}

#[cfg(any(
    target_os = "linux",
    target_os = "windows",
    target_os = "macos",
    target_os = "ios"
))]
#[test]
fn native_midi_contexts_refuse_before_opening_ports() {
    let (tx, _rx) = crossbeam_channel::bounded(4);
    let audio = AudioState::new(tx, &AudioConfig::default());
    let memory = audio.memory();
    let baseline = memory.usage(None).reserved_bytes;
    let (producer, reader) = channel(
        &audio,
        MidiInputOptions {
            capacity: 1,
            max_message_bytes: 3,
        },
    )
    .unwrap();
    let retained = memory.usage(None).reserved_bytes;
    memory.set_limit(None, retained).unwrap();
    let allocations = measure_memory_operations(|| {
        assert!(matches!(
            crate::midi::backend::open_input(&memory, "no-port-should-be-opened", producer),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!(allocations.allocations, 0);
    assert!(reader.status().closed);
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    drop(reader);
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    memory.set_limit(None, baseline).unwrap();
    let allocations = measure_memory_operations(|| {
        assert!(matches!(
            crate::midi::backend::open_output(&memory, "no-port-should-be-opened"),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((allocations.allocations, allocations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
}
