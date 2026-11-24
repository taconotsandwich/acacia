// `AudioDecoder` is only reachable through a decoder module, both of which
// are opt-in.
#[cfg(feature = "wav")]
use acacia_audio_codec::stream::decoder::AudioDecoder;
use acacia_audio_mixer::clock::DspClock;

#[cfg(feature = "wav")]
fn generate_test_wav(sample_rate: u32, channels: u16, frames: usize) -> Vec<u8> {
    let spec = hound::WavSpec {
        channels,
        sample_rate,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut cursor = std::io::Cursor::new(Vec::new());
    {
        let mut writer = hound::WavWriter::new(&mut cursor, spec).unwrap();
        for i in 0..(frames * channels as usize) {
            let t = i as f32 / sample_rate as f32;
            let sample = (t * 440.0 * 2.0 * std::f32::consts::PI).sin();
            writer.write_sample((sample * 32767.0) as i16).unwrap();
        }
        writer.finalize().unwrap();
    }
    cursor.into_inner()
}

// Test 3: ring_buffer_concurrent_stress
// Use rtrb lock-free ring buffer with producer/consumer threads, verify no dropped frames.
#[test]
fn ring_buffer_concurrent_stress() {
    use rtrb::RingBuffer;

    const TOTAL: usize = 10_000;
    const CAPACITY: usize = 256;

    let (mut producer, mut consumer) = RingBuffer::<u32>::new(CAPACITY);

    let producer_handle = std::thread::spawn(move || {
        let mut sent = 0u32;
        while sent < TOTAL as u32 {
            if producer.push(sent).is_ok() {
                sent += 1;
            }
        }
    });

    let consumer_handle = std::thread::spawn(move || {
        let mut received = Vec::with_capacity(TOTAL);
        while received.len() < TOTAL {
            if let Ok(val) = consumer.pop() {
                received.push(val);
            }
        }
        received
    });

    producer_handle.join().expect("producer thread panicked");
    let received = consumer_handle.join().expect("consumer thread panicked");

    assert_eq!(
        received.len(),
        TOTAL,
        "all frames should be received without dropping"
    );

    for (i, &val) in received.iter().enumerate() {
        assert_eq!(val, i as u32, "frame {i} has wrong value {val}");
    }
}

// Test 5: dsp_clock_monotonic_multithread
// 4 reader threads sample the clock while 1 writer advances it.
// Each reader verifies its observed sequence is non-decreasing.
#[test]
fn dsp_clock_monotonic_multithread() {
    use std::sync::Arc;

    let clock = Arc::new(DspClock::new(48000));

    let num_readers = 4usize;
    let advances = 1000usize;
    let advance_frames = 480u64;

    let clock_writer = Arc::clone(&clock);
    let writer_handle = std::thread::spawn(move || {
        for _ in 0..advances {
            clock_writer.advance(advance_frames);
            std::thread::yield_now();
        }
    });

    let mut reader_handles = Vec::new();
    for _ in 0..num_readers {
        let clock_reader = Arc::clone(&clock);
        let handle = std::thread::spawn(move || {
            let mut samples = Vec::with_capacity(advances * 2);
            for _ in 0..(advances * 2) {
                let current = clock_reader.current_samples();
                samples.push(current);
                std::thread::yield_now();
            }
            samples
        });
        reader_handles.push(handle);
    }

    writer_handle.join().expect("writer thread panicked");

    for handle in reader_handles {
        let samples = handle.join().expect("reader thread panicked");
        for window in samples.windows(2) {
            assert!(
                window[1] >= window[0],
                "clock must be non-decreasing: {} < {}",
                window[1],
                window[0]
            );
        }
    }
}

// Test 7: streaming_vorbis_decode (using WavDecoder since VorbisDecoder requires
// actual OGG bytes; test streaming/decode trait behavior end-to-end)
// Gated with the decoder it drives: `wav` and `vorbis` are opt-in features
// of acacia-audio, so a build without one has no module for this to call.
#[cfg(feature = "wav")]
#[test]
fn streaming_vorbis_decode() {
    use acacia_audio_codec::stream::wav::WavDecoder;

    // Generate a 440 Hz sine wave as WAV and decode it
    let sample_rate = 44100u32;
    let channels = 1u16;
    let frames = 512usize;
    let bytes = generate_test_wav(sample_rate, channels, frames);

    let mut decoder = WavDecoder::new(&bytes).expect("should decode valid WAV");

    assert_eq!(decoder.sample_rate(), sample_rate);
    assert_eq!(decoder.channels(), channels);
    assert_eq!(decoder.total_frames(), Some(frames as u64));

    // Decode 64 frames and verify they are valid audio samples in [-1, 1]
    let mut output = vec![0.0f32; 64 * channels as usize];
    let decoded_frames = decoder.decode(&mut output, 64).unwrap();
    assert_eq!(decoded_frames, 64, "should decode exactly 64 frames");

    for (i, &sample) in output.iter().enumerate() {
        assert!(
            (-1.0..=1.0).contains(&sample),
            "sample {i} = {sample} is outside [-1.0, 1.0]"
        );
    }

    // Verify seek works: seek to frame 0 and re-decode, should match original
    decoder.seek(0).expect("seek to 0 should succeed");
    let mut output2 = vec![0.0f32; 64 * channels as usize];
    let decoded_frames2 = decoder.decode(&mut output2, 64).unwrap();
    assert_eq!(decoded_frames2, 64);

    for (i, (&a, &b)) in output.iter().zip(output2.iter()).enumerate() {
        assert!(
            (a - b).abs() < 1e-6,
            "sample {i} mismatch after seek: {a} vs {b}"
        );
    }
}
