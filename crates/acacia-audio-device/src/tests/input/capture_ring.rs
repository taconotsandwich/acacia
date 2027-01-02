use super::*;
use acacia_audio_mixer::input::types::AudioInputDiagnostics;
use acacia_audio_mixer::input::types::AudioInputPosition;

#[test]
fn whole_frames_go_in_and_the_rest_counts_as_overflow() {
    let clock = clock(48_000);
    let (mut writer, mut reader) = ring(4, 2, &clock);

    // Three whole frames; the stray seventh sample is not a frame.
    writer.write(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0]);
    assert_eq!(reader.available_frames(), 3);
    assert_eq!(
        reader.position(),
        AudioInputPosition::default()
            .with_captured(3)
            .with_consumed(0)
            .with_dsp_sample(0)
    );

    // Three more frames with room for one.
    writer.write(&[8.0; 6]);
    assert_eq!(reader.available_frames(), 4);
    assert_eq!(reader.position().captured, 4);
    assert_eq!(
        reader.diagnostics(),
        AudioInputDiagnostics::default()
            .with_overflow_frames(2)
            .with_overflows(1)
    );

    let mut out = [0.0; 5];
    assert_eq!(reader.pop_frames(&mut out).frames, 2);
    assert_eq!(out, [1.0, 2.0, 3.0, 4.0, 0.0]);
    assert_eq!(reader.position().consumed, 2);
    assert_eq!(reader.available_frames(), 2);

    let mut rest = [0.0; 8];
    assert_eq!(reader.pop_frames(&mut rest).frames, 1);
    assert_eq!(&rest[..2], &[5.0, 6.0]);
    assert_eq!(reader.pop_frames(&mut rest).frames, 1);
    assert_eq!(&rest[..2], &[8.0, 8.0]);
    assert_eq!(reader.pop_frames(&mut rest).frames, 0);
    assert_eq!(reader.position().consumed, 4);
}

#[test]
fn every_block_is_stamped_with_the_dsp_clock() {
    let clock = clock(48_000);
    let (mut writer, reader) = ring(64, 1, &clock);

    clock.advance(100);
    writer.write(&[0.0; 16]);
    assert_eq!(
        reader.position(),
        AudioInputPosition::default()
            .with_captured(16)
            .with_consumed(0)
            .with_dsp_sample(100)
    );

    clock.advance(50);
    writer.write(&[0.0; 8]);
    assert_eq!(
        reader.position(),
        AudioInputPosition::default()
            .with_captured(24)
            .with_consumed(0)
            .with_dsp_sample(150)
    );
}

#[test]
fn the_stamp_never_mixes_two_writes() {
    const WRITES: u64 = 200_000;
    let stamp = Arc::new(ClockStamp::default());
    let writer = {
        let stamp = Arc::clone(&stamp);
        std::thread::spawn(move || {
            for captured in 1..=WRITES {
                stamp.store(captured, captured * 7);
            }
        })
    };

    let mut seen = 0;
    while seen < WRITES {
        let (captured, dsp_sample) = stamp.load();
        assert_eq!(dsp_sample, captured * 7);
        assert!(captured >= seen);
        seen = captured;
    }
    writer.join().unwrap();
}

#[test]
fn writing_never_allocates() {
    let clock = clock(48_000);
    let (mut writer, _reader) = ring(1_024, 2, &clock);
    let block = vec![0.5; 1_024];

    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        writer.write(&block);
        writer.write(&block);
        // The third block overflows.
        writer.write(&block);
    });

    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    assert_eq!(_reader.diagnostics().overflow_frames, 512);
}

#[test]
fn the_first_error_message_stays() {
    let clock = clock(48_000);
    let (writer, reader) = ring(8, 1, &clock);
    assert!(!reader.shared().lost());
    assert_eq!(reader.shared().error(), None);

    writer.shared().report_lost("unplugged".to_string());
    writer.shared().report_lost("stream stopped".to_string());

    assert!(reader.shared().lost());
    assert_eq!(reader.shared().error().as_deref(), Some("unplugged"));
}
