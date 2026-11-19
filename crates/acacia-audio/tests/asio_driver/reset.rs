use super::*;

fn assert_invalidated(result: Result<cpal::FrameCount, cpal::Error>) {
    assert!(matches!(result, Err(error) if error.kind() == cpal::ErrorKind::StreamInvalidated));
}

#[test]
#[ignore = "requires the SDK fixture drivers with reset, resync, buffer and rate event injection"]
fn driver_events_require_duplex_teardown_before_reopen() {
    let _test = DRIVER_TEST.lock().unwrap();
    let host = cpal::host_from_id(cpal::HostId::Asio).unwrap();
    let id = device_id("ACACIA_ASIO_TEST_FLOAT64_DEVICE");
    let config = StreamConfig {
        channels: 2,
        sample_rate: 48000,
        buffer_size: BufferSize::Fixed(256),
    };
    for event in ["reset", "resync", "buffer", "rate"] {
        println!("Checking driver event: {event}");
        // Clear the injection after stream teardown even if an assertion fails.
        let injection = FixtureControl::new(EVENT);
        let device = host.device_by_id(&id).unwrap();
        let input_frames = Arc::new(AtomicUsize::new(0));
        let output_frames = Arc::new(AtomicUsize::new(0));
        let input_failed = Arc::new(AtomicBool::new(false));
        let output_failed = Arc::new(AtomicBool::new(false));
        let input = build_direction(
            &device,
            true,
            config,
            input_frames.clone(),
            input_failed.clone(),
        )
        .unwrap();
        let output = build_direction(
            &device,
            false,
            config,
            output_frames.clone(),
            output_failed.clone(),
        )
        .unwrap();
        input.play().unwrap();
        output.play().unwrap();
        wait_for_frames(&input_frames, &input_failed);
        wait_for_frames(&output_frames, &output_failed);
        injection.set(event);
        let deadline = Instant::now() + Duration::from_secs(2);
        while !input_failed.load(Ordering::Relaxed) || !output_failed.load(Ordering::Relaxed) {
            assert!(
                Instant::now() < deadline,
                "{event} did not notify both directions"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        for stream in [&input, &output] {
            assert_invalidated(stream.buffer_size());
            assert!(
                matches!(stream.pause(), Err(error) if error.kind() == cpal::ErrorKind::StreamInvalidated)
            );
            assert!(
                matches!(stream.play(), Err(error) if error.kind() == cpal::ErrorKind::StreamInvalidated)
            );
        }
        injection.clear();
        let frames = (
            input_frames.load(Ordering::Relaxed),
            output_frames.load(Ordering::Relaxed),
        );
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(
            frames,
            (
                input_frames.load(Ordering::Relaxed),
                output_frames.load(Ordering::Relaxed)
            ),
            "invalidated streams resumed callbacks"
        );
        drop(input);
        let retry = build_direction(
            &device,
            true,
            config,
            input_frames.clone(),
            input_failed.clone(),
        );
        assert!(
            matches!(retry, Err(error) if error.kind() == cpal::ErrorKind::StreamInvalidated),
            "reused the invalidated driver while its output remained alive"
        );
        drop(output);
        input_frames.store(0, Ordering::Relaxed);
        input_failed.store(false, Ordering::Relaxed);
        let reopened = build_direction(
            &device,
            true,
            config,
            input_frames.clone(),
            input_failed.clone(),
        )
        .unwrap();
        reopened.play().unwrap();
        wait_for_frames(&input_frames, &input_failed);
        assert_eq!(reopened.buffer_size().unwrap(), 256);
        drop(reopened);
    }
}
