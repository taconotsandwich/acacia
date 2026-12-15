use super::*;
use crate::test_host::TestHost;

fn setup(capacity: u32) -> (TestHost, Producer, Reader) {
    let (audio, _deadlines) = TestHost::new();
    let (producer, reader) = channel(
        &audio,
        MidiInputOptions {
            capacity,
            max_message_bytes: 8,
        },
    )
    .unwrap();
    (audio, producer, reader)
}

#[test]
fn input_slots_preserve_timestamps_and_short_reads_without_callback_allocation() {
    let (audio, mut producer, mut reader) = setup(2);
    audio.clock_handle().advance(128);
    let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        producer.push(170, &[0x90, 60, 100, 61, 110]);
    });
    assert_eq!((memory.allocations, memory.deallocations), (0, 0));
    assert_eq!((reader.status().buffered, reader.status().buffered_bytes), (2, 6));
    assert_eq!(reader.next_message_bytes(), 3);
    let mut short = [0x77; 2];
    assert!(reader.read(&mut short).is_err());
    assert_eq!(short, [0x77; 2]);
    assert_eq!((reader.status().buffered, reader.status().buffered_bytes), (2, 6));
    let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        producer.push(180, &[62, 120]);
    });
    assert_eq!((memory.allocations, memory.deallocations), (0, 0));
    assert_eq!(reader.status().dropped, 1);
    let mut bytes = [0x77; 8];
    let info = reader.read(&mut bytes).unwrap().unwrap();
    assert_eq!(
        info,
        MidiInputEventInfo {
            timestamp_micros: 170,
            dsp_sample: 128,
            byte_count: 3,
            clock_paused: false
        }
    );
    assert_eq!(bytes, [0x90, 60, 100, 0x77, 0x77, 0x77, 0x77, 0x77]);
    audio.clock_handle().set_paused(true);
    producer.push(190, &[63, 127]);
    assert_eq!(reader.poll().unwrap().message.as_bytes(), [0x90, 61, 110]);
    let event = reader.poll().unwrap();
    assert_eq!(event.message.as_bytes(), [0x90, 63, 127]);
    assert!(event.info.clock_paused);
    assert_eq!(event.info.timestamp_micros, 190);
    assert_eq!(reader.status().buffered_bytes, 0);
    assert!(reader.poll().is_none());
    assert_eq!(reader.status().decoder.messages, 4);
}

#[test]
fn input_decodes_fragments_and_reports_oversized_messages_separately_from_queue_overflow() {
    let (_audio, mut producer, mut reader) = setup(4);
    producer.push(1, &[0xf0, 0x7d, 1, 0xf8]);
    producer.push(2, &[2, 0xf7, 0xf0, 0x7d, 0, 1, 2, 3, 4, 5, 6, 0xf7, 0x80, 60, 0]);
    assert_eq!(reader.status().decoder.oversized, 1);
    assert_eq!(reader.status().dropped, 0);
    let realtime = reader.poll().unwrap();
    assert_eq!(realtime.message.as_bytes(), [0xf8]);
    assert_eq!(realtime.info.timestamp_micros, 1);
    let sysex = reader.poll().unwrap();
    assert_eq!(sysex.message.as_bytes(), [0xf0, 0x7d, 1, 2, 0xf7]);
    assert_eq!(sysex.info.timestamp_micros, 2);
    drop(producer);
    assert!(reader.status().closed);
    assert_eq!(reader.poll().unwrap().message.as_bytes(), [0x80, 60, 0]);
    assert!(reader.poll().is_none());
}

#[test]
fn input_ring_survives_concurrent_producer_and_reader_without_reordering_or_leaking_slots() {
    let (_audio, mut producer, mut reader) = setup(8);
    let writer = std::thread::spawn(move || {
        for index in 0..10_000u64 {
            producer.push(index, &[0x90, (index % 128) as u8, 100]);
        }
    });
    let mut received = 0;
    let mut previous = None;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        if let Some(event) = reader.poll() {
            assert!(previous.is_none_or(|value| value < event.info.timestamp_micros));
            previous = Some(event.info.timestamp_micros);
            assert_eq!(
                event.message.as_bytes(),
                [0x90, (event.info.timestamp_micros % 128) as u8, 100]
            );
            received += 1;
        } else if reader.status().closed && reader.next_message_bytes() == 0 {
            break;
        } else {
            assert!(std::time::Instant::now() < deadline, "producer did not finish");
            std::thread::yield_now();
        }
    }
    writer.join().unwrap();
    assert_eq!(received + reader.status().dropped, 10_000);
    assert_eq!(reader.status().buffered_bytes, 0);
    assert_eq!(reader.status().decoder.messages, 10_000);
}

#[test]
fn input_memory_limits_are_checked_before_allocating() {
    for options in [
        MidiInputOptions {
            capacity: 0,
            max_message_bytes: 3,
        },
        MidiInputOptions {
            capacity: 1,
            max_message_bytes: 2,
        },
        MidiInputOptions {
            capacity: 1,
            max_message_bytes: 1_048_577,
        },
        MidiInputOptions {
            capacity: 65,
            max_message_bytes: 1_048_576,
        },
    ] {
        assert!(options.validate().is_err());
    }
}

fn input_handle(audio: &TestHost, reader: Reader) -> MidiInput {
    MidiInput {
        port: MidiPortInfo {
            id: "test-port".into(),
            name: "Test port".into(),
            direction: crate::MidiDirection::Input,
        },
        connection: None,
        reader,
        last_error: None,
        port_storage: audio
            .memory()
            .reserve(acacia_audio_core::AudioMemoryCategory::Dsp, 0)
            .unwrap(),
    }
}

#[test]
fn an_input_reads_its_queue_through_its_own_handle() {
    let (audio, mut producer, reader) = setup(2);
    let mut input = input_handle(&audio, reader);
    producer.push(5, &[0x90, 60, 100]);
    assert_eq!(input.next_message_bytes(), 3);
    let mut bytes = [0; 3];
    let info = input.read(&mut bytes).unwrap().unwrap();
    assert_eq!((info.timestamp_micros, info.byte_count), (5, 3));
    assert_eq!(bytes, [0x90, 60, 100]);
    assert_eq!(input.next_message_bytes(), 0);
    assert!(input.read(&mut bytes).unwrap().is_none());
    assert!(!input.status().connected);
}

#[test]
fn an_input_polls_buffered_events_through_its_own_handle() {
    let (audio, mut producer, reader) = setup(2);
    let mut input = input_handle(&audio, reader);
    producer.push(9, &[0x90, 62, 99]);
    let event = input.poll().expect("input poll returns buffered message");
    assert_eq!(event.info.timestamp_micros, 9);
    assert_eq!(event.message.as_bytes(), [0x90, 62, 99]);
    assert!(input.poll().is_none());
}
