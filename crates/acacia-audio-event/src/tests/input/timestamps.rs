use super::*;
#[cfg(feature = "ffi")]
use acacia_audio_device::AudioInput;
#[cfg(feature = "ffi")]
use acacia_audio_device::AudioInputSession;
#[cfg(test)]
use acacia_audio_mixer::input::ring::construction::capture_ring;
use acacia_audio_mixer::input::timestamp::AudioTimestampSource;
use acacia_audio_mixer::input::timestamp::CaptureTimestamp;

fn host(nanos: u64, delay: u64) -> CaptureTimestamp {
    CaptureTimestamp {
        host_time_nanos: nanos,
        callback_delay_nanos: delay,
        source: AudioTimestampSource::Host,
    }
}

#[test]
fn partial_reads_keep_the_first_frames_host_and_output_clock_positions() {
    let clock = clock(48_000);
    clock.advance(96_000);
    let (mut writer, mut reader) = capture_ring(
        256,
        2,
        24_000,
        Arc::clone(&clock),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    writer.write_at(&[0.5; 256], host(1_000_000_000, 10_000_000));
    let mut out = [0.0; 96];
    let first = reader.pop_frames(&mut out);
    assert_eq!(first.frames, 48);
    assert_eq!(first.source_frame, 0);
    assert_eq!(first.host_time_nanos, 1_000_000_000);
    assert_eq!(first.dsp_sample, 95_520);
    assert_eq!(first.dsp_sample_rate, 48_000);
    assert_eq!(first.timestamp_source, AudioTimestampSource::Host);
    assert!(!first.discontinuous);
    clock.advance(48_000);
    let next = reader.pop_frames(&mut out);
    assert_eq!(next.source_frame, 48);
    assert_eq!(next.host_time_nanos, 1_002_000_000);
    assert_eq!(next.dsp_sample, 95_616);
    assert_eq!(next.dropped_frames, 0);
}

#[test]
fn overflow_is_reported_once_when_the_next_delivered_span_arrives() {
    let (mut writer, mut reader) = ring(4, 1, &clock(48_000));
    writer.write(&[1.0; 7]);
    writer.write(&[2.0; 3]);
    let mut out = [0.0; 8];
    let first = reader.pop_frames(&mut out);
    assert_eq!(first.frames, 4);
    assert!(!first.discontinuous);
    assert_eq!(reader.pop_frames(&mut out).frames, 0);
    writer.write(&[3.0; 4]);
    let gap = reader.pop_frames(&mut out[..1]);
    assert_eq!(gap.source_frame, 10);
    assert_eq!(gap.dropped_frames, 6);
    assert!(gap.discontinuous);
    assert_eq!(out[0], 3.0);
    let rest = reader.pop_frames(&mut out);
    assert_eq!(rest.source_frame, 11);
    assert_eq!(rest.frames, 3);
    assert_eq!(rest.dropped_frames, 0);
    assert!(!rest.discontinuous);
    assert_eq!(reader.diagnostics().overflow_frames, 6);
}

#[test]
fn small_packets_and_partial_reads_cannot_desynchronize_metadata() {
    let (mut writer, mut reader) = ring(3, 1, &clock(48_000));
    let mut out = [0.0; 1];
    for frame in 0..100 {
        writer.write_at(&[frame as f32], host(frame * 30_000, 0));
        let read = reader.pop_frames(&mut out);
        assert_eq!(read.source_frame, frame);
        assert_eq!(read.host_time_nanos, frame * 30_000);
        assert_eq!(out[0], frame as f32);
    }
    for frame in 100..104 {
        writer.write_at(&[frame as f32], host(frame * 30_000, 0));
    }
    for frame in 100..103 {
        let read = reader.pop_frames(&mut out);
        assert_eq!(read.source_frame, frame);
        assert_eq!(read.host_time_nanos, frame * 30_000);
        assert_eq!(out[0], frame as f32);
    }
    writer.write_at(&[104.0], host(104 * 30_000, 0));
    let read = reader.pop_frames(&mut out);
    assert_eq!(read.source_frame, 104);
    assert_eq!(read.dropped_frames, 1);
}

#[test]
fn conversion_reports_fractional_time_and_keeps_each_callbacks_clock() {
    let clock = clock(48_000);
    clock.advance(1000);
    let (mut writer, mut reader) = capture_ring(
        1024,
        1,
        24_000,
        Arc::clone(&clock),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    writer.write_at(&[1.0; 128], host(1_000_000, 0));
    clock.advance(300);
    writer.write_at(&[1.0; 512], host(10_000_000, 0));
    let mut converter = Converter::new(24_000, 48_000, 1, 1, None).unwrap();
    let mut out = [0.0; 1];
    let first = converter.read(&mut reader, &mut out);
    assert_eq!(first.frames, 1);
    assert_eq!(first.host_time_nanos, 1_000_000);
    let fractional = converter.read(&mut reader, &mut out);
    assert_eq!(fractional.source_frame, 0);
    assert_eq!(fractional.host_time_nanos, 1_020_833);
    assert_eq!(fractional.dsp_sample, 1001);
    for _ in 2..256 {
        assert_eq!(converter.read(&mut reader, &mut out).frames, 1);
    }
    let next = converter.read(&mut reader, &mut out);
    assert_eq!(next.source_frame, 128);
    assert_eq!(next.host_time_nanos, 10_000_000);
    assert_eq!(next.dsp_sample, 1300);
}

#[test]
fn conversion_flushes_the_old_span_and_resets_history_at_a_gap() {
    for (source_rate, output_rate) in [(24_000, 48_000), (48_000, 24_000)] {
        let clock = clock(output_rate);
        let (mut writer, mut reader) = capture_ring(
            512,
            1,
            source_rate,
            Arc::clone(&clock),
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap();
        let mut converter = Converter::new(source_rate, output_rate, 1, 1, None).unwrap();
        writer.write(&[1.0; 576]);
        let mut out = [0.0; 2048];
        let first = converter.read(&mut reader, &mut out);
        assert!(first.frames > 0);
        writer.write(&[0.0; 512]);
        let tail = converter.read(&mut reader, &mut out);
        assert!(tail.frames > 0);
        assert!(!tail.discontinuous);
        let gap = converter.read(&mut reader, &mut out[..1]);
        assert_eq!(gap.frames, 1);
        assert_eq!(gap.source_frame, 576);
        assert_eq!(gap.dropped_frames, 64);
        assert!(gap.discontinuous);
        assert_eq!(out[0], 0.0, "old audio must not bleed across the gap");
        let rest = converter.read(&mut reader, &mut out);
        assert!(rest.frames > 0);
        assert!(!rest.discontinuous);
        assert_eq!(rest.dropped_frames, 0);
        assert!(out[..rest.frames].iter().all(|sample| *sample == 0.0));
    }
}

#[cfg(feature = "ffi")]
#[test]
fn ffi_reads_preserve_timestamps_and_gap_metadata() {
    use acacia_scripting_core::abi::Out;
    use acacia_scripting_core::ffi::world_ptr::enter_world;
    use acacia_scripting_core::{FfiAudioPcmRead, StatusCode};
    let clock = clock(48_000);
    clock.advance(5000);
    let (mut writer, reader) = ring(4, 1, &clock);
    let session = AudioInputSession::with_capture(reader, format(48_000, 1, 48_000, 1)).unwrap();
    let mut input = AudioInput::new();
    let id = input.retain_managed(session);
    let mut world = acacia_ecs::world::World::new();
    world.insert_resource(input);
    let mut samples = [0.0; 4];
    let mut read = FfiAudioPcmRead {
        source_frame: 0,
        host_time_nanos: 0,
        dsp_sample: 0,
        dropped_frames: 0,
        frames: 0,
        dsp_sample_rate: 0,
        discontinuous: 0,
        timestamp_source: 0,
    };
    enter_world(&mut world, |_| {
        writer.write_at(&[1.0; 9], host(1_000_000_000, 0));
        assert_eq!(
            // SAFETY: `samples` is writable for the 4 floats passed with it.
            unsafe {
                acacia_audio_device::ffi::input::acacia_audio_input_read(
                    id.0,
                    samples.as_mut_ptr(),
                    4,
                    Out::from(&mut read),
                )
            },
            StatusCode::Ok
        );
        writer.write_at(&[0.5; 4], host(2_000_000_000, 1_000_000));
        assert_eq!(
            // SAFETY: `samples` is writable for the 4 floats passed with it.
            unsafe {
                acacia_audio_device::ffi::input::acacia_audio_input_read(
                    id.0,
                    samples.as_mut_ptr(),
                    4,
                    Out::from(&mut read),
                )
            },
            StatusCode::Ok
        );
    })
    .expect("no world is bound");
    assert_eq!(read.frames, 4);
    assert_eq!(read.source_frame, 9);
    assert_eq!(read.host_time_nanos, 2_000_000_000);
    assert_eq!(read.dsp_sample, 4952);
    assert_eq!(read.dsp_sample_rate, 48_000);
    assert_eq!(read.dropped_frames, 5);
    assert_eq!(read.discontinuous, 1);
    assert_eq!(read.timestamp_source, 1);
    assert_eq!(samples, [0.5; 4]);
}

#[test]
fn upstream_drops_preserve_queued_pcm_and_advance_only_the_source_clock() {
    let (mut writer, mut reader) = ring(4, 1, &clock(48_000));
    writer.write(&[1.0; 6]);
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        writer.skip_frames(12);
        writer.skip_frames(3);
        writer.skip_frames(0);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(reader.position().captured, 4);
    assert_eq!(reader.diagnostics().overflow_frames, 17);
    assert_eq!(reader.diagnostics().overflows, 3);
    let mut out = [0.0; 4];
    let first = reader.pop_frames(&mut out);
    assert_eq!((first.frames, first.source_frame), (4, 0));
    assert!(!first.discontinuous);
    assert_eq!(out, [1.0; 4]);
    writer.write(&[2.0; 4]);
    let resumed = reader.pop_frames(&mut out[..1]);
    assert_eq!((resumed.source_frame, resumed.dropped_frames), (21, 17));
    assert_eq!(resumed.host_time_nanos, 437_500);
    assert!(resumed.discontinuous);
    assert_eq!(out[0], 2.0);
    let rest = reader.pop_frames(&mut out);
    assert_eq!((rest.source_frame, rest.dropped_frames), (22, 0));
    assert!(!rest.discontinuous);
    assert_eq!(reader.position().captured, 8);
    assert_eq!(reader.position().consumed, 8);
}
