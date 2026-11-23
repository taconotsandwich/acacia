use super::*;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

fn data<T: SizedSample>(samples: &mut [T]) -> Data {
    // SAFETY: every caller retains its backing slice for the entire use of this Data.
    unsafe { Data::from_parts(samples.as_mut_ptr().cast(), samples.len(), T::FORMAT) }
}

fn roundtrip<T: SizedSample>()
where
    f32: FromSample<T>,
{
    let frames = CHUNK_FRAMES * 3 + 7;
    let channels = 3;
    let mut buffer = vec![T::EQUILIBRIUM; frames * channels];
    let mut output = DevicePcm::new(channels as u16, T::FORMAT, None).unwrap();
    let mut input = DevicePcm::new(channels as u16, T::FORMAT, None).unwrap();
    let mut rendered = 0;
    let mut captured = 0;
    let mut chunks = 0;
    let mut raw = data(&mut buffer);
    let operations = measure_memory_operations(|| {
        let missing = output.output(&mut raw, |pcm| {
            for frame in pcm.chunks_exact_mut(channels) {
                frame.copy_from_slice(&[-0.5, 0.0, 0.25]);
                rendered += 1;
            }
            1
        });
        assert_eq!(missing, 4);
        input.input(&raw, |pcm, offset| {
            assert_eq!(offset, captured);
            for frame in pcm.chunks_exact(channels) {
                assert_eq!(frame, [-0.5, 0.0, 0.25]);
                captured += 1;
            }
            chunks += 1;
        });
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!((rendered, captured, chunks), (frames, frames, 4));
}

#[test]
fn every_converted_pcm_format_preserves_channels_across_large_callbacks_without_allocating() {
    roundtrip::<i8>();
    roundtrip::<i16>();
    roundtrip::<cpal::I24>();
    roundtrip::<i32>();
    roundtrip::<i64>();
    roundtrip::<u8>();
    roundtrip::<u16>();
    roundtrip::<cpal::U24>();
    roundtrip::<u32>();
    roundtrip::<u64>();
    roundtrip::<f64>();
}

fn saturation<T: SizedSample + PartialEq + std::fmt::Debug>(minimum: T, maximum: T) {
    let mut pcm = DevicePcm::new(1, T::FORMAT, None).unwrap();
    let mut samples = [T::EQUILIBRIUM; 9];
    pcm.output(&mut data(&mut samples), |out| {
        out.copy_from_slice(&[
            f32::NEG_INFINITY,
            -2.0,
            -1.0,
            0.0,
            1.0,
            2.0,
            f32::INFINITY,
            f32::NAN,
            -0.0,
        ]);
        0
    });
    assert_eq!(samples[..3], [minimum; 3]);
    assert_eq!(samples[3], T::EQUILIBRIUM);
    assert_eq!(samples[4..7], [maximum; 3]);
    assert_eq!(samples[7..], [T::EQUILIBRIUM; 2]);
}

#[test]
fn integer_full_scale_saturates_and_nonfinite_values_do_not_wrap_or_break_unsigned_silence() {
    saturation::<i8>(i8::MIN, i8::MAX);
    saturation::<i16>(i16::MIN, i16::MAX);
    saturation::<cpal::I24>(
        cpal::I24::new(-8_388_608).unwrap(),
        cpal::I24::new(8_388_607).unwrap(),
    );
    saturation::<i32>(i32::MIN, i32::MAX);
    saturation::<i64>(i64::MIN, i64::MAX);
    saturation::<u8>(u8::MIN, u8::MAX);
    saturation::<u16>(u16::MIN, u16::MAX);
    saturation::<cpal::U24>(
        cpal::U24::new(0).unwrap(),
        cpal::U24::new(16_777_215).unwrap(),
    );
    saturation::<u32>(u32::MIN, u32::MAX);
    saturation::<u64>(u64::MIN, u64::MAX);
}

#[test]
fn float32_passes_the_original_slice_once_without_changing_headroom() {
    let mut pcm = DevicePcm::new(2, SampleFormat::F32, None).unwrap();
    assert!(pcm.scratch.is_empty());
    let mut samples = vec![0.0; CHUNK_FRAMES * 4];
    let pointer = samples.as_ptr();
    let mut raw = data(&mut samples);
    let mut calls = 0;
    let operations = measure_memory_operations(|| {
        assert_eq!(
            pcm.output(&mut raw, |out| {
                assert_eq!(out.as_ptr(), pointer);
                out.fill(2.0);
                calls += 1;
                7
            }),
            7
        );
        pcm.input(&raw, |input, offset| {
            assert_eq!(offset, 0);
            assert_eq!(input.as_ptr(), pointer);
            assert!(input.iter().all(|sample| *sample == 2.0));
            calls += 1;
        });
    });
    assert_eq!(calls, 2);
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
}

#[test]
fn float64_preserves_float_headroom() {
    let mut pcm = DevicePcm::new(1, SampleFormat::F64, None).unwrap();
    let mut samples = [0.0_f64; 2];
    pcm.output(&mut data(&mut samples), |out| {
        out.copy_from_slice(&[-2.5, 3.0]);
        0
    });
    assert_eq!(samples, [-2.5, 3.0]);
}

#[test]
fn capture_chunks_advance_host_time_but_keep_the_original_callback_time() {
    let timestamp = acacia_audio_mixer::input::timestamp::CaptureTimestamp {
        host_time_nanos: 4_000_000_000,
        callback_delay_nanos: 100_000_000,
        source: acacia_audio_mixer::input::timestamp::AudioTimestampSource::Host,
    };
    for frames in [0, 1024, 2048, 3072] {
        let advanced = timestamp.advance(frames, 48_000);
        assert_eq!(
            advanced.host_time_nanos,
            4_000_000_000 + frames as u64 * 1_000_000_000 / 48_000
        );
        assert_eq!(
            advanced.host_time_nanos + advanced.callback_delay_nanos,
            4_100_000_000
        );
        assert_eq!(advanced.source, timestamp.source);
    }
}

#[test]
fn unsupported_dsd_and_invalid_channels_are_rejected_before_opening() {
    for format in [
        SampleFormat::DsdU8,
        SampleFormat::DsdU16,
        SampleFormat::DsdU32,
    ] {
        assert!(matches!(
            DevicePcm::new(2, format, None),
            Err(AudioError::InvalidParameter {
                name: "device sample format",
                ..
            })
        ));
    }
    assert!(DevicePcm::new(0, SampleFormat::I16, None).is_err());
    assert!(DevicePcm::new(65, SampleFormat::I16, None).is_err());
}

#[test]
fn device_pcm_admission_precedes_integer_scratch_and_follows_its_lifetime() {
    let memory = AudioMemory::default();
    memory
        .set_limit(Some(AudioMemoryCategory::Streams), 0)
        .unwrap();
    let bytes = (CHUNK_FRAMES * 64 * size_of::<f32>()) as u64;
    let operations = measure_memory_operations(|| {
        assert!(
            matches!(DevicePcm::new(64, SampleFormat::I16, Some(&memory)),
            Err(AudioError::MemoryBudget { requested, available: 0, .. }) if requested == bytes)
        );
        let _pass = DevicePcm::new(64, SampleFormat::F32, Some(&memory)).unwrap();
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory
        .set_limit(Some(AudioMemoryCategory::Streams), bytes)
        .unwrap();
    let pcm = DevicePcm::new(64, SampleFormat::I16, Some(&memory)).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    assert!(matches!(
        DevicePcm::new(64, SampleFormat::I16, Some(&memory)),
        Err(AudioError::MemoryBudget { .. })
    ));
    drop(pcm);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
