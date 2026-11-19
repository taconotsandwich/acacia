use super::*;

fn failed_duplex_preserves_existing(mode: &str) {
    let _test = DRIVER_TEST.lock().unwrap();
    let host = cpal::host_from_id(cpal::HostId::Asio).unwrap();
    let id = device_id("ACACIA_ASIO_TEST_FLOAT64_DEVICE");
    let config = StreamConfig {
        channels: 2,
        sample_rate: 48000,
        buffer_size: BufferSize::Fixed(256),
    };
    for input in [true, false] {
        let device = host.device_by_id(&id).unwrap();
        let frames = Arc::new(AtomicUsize::new(0));
        let failed = Arc::new(AtomicBool::new(false));
        let active =
            build_direction(&device, input, config, frames.clone(), failed.clone()).unwrap();
        active.play().unwrap();
        wait_for_frames(&frames, &failed);
        let failure = FixtureControl::new(FAILURE);
        failure.set(mode);
        let new_frames = Arc::new(AtomicUsize::new(0));
        let second = build_direction(&device, !input, config, new_frames.clone(), failed.clone());
        assert!(second.is_err(), "fixture did not reject {mode}");
        drop(failure);
        frames.store(0, Ordering::Relaxed);
        wait_for_frames(&frames, &failed);
        assert_eq!(active.buffer_size().unwrap(), 256);
        assert_eq!(new_frames.load(Ordering::Relaxed), 0);
        // The failed setup must also leave the driver usable for a later retry.
        let second =
            build_direction(&device, !input, config, new_frames.clone(), failed.clone()).unwrap();
        second.play().unwrap();
        frames.store(0, Ordering::Relaxed);
        wait_for_frames(&frames, &failed);
        wait_for_frames(&new_frames, &failed);
        drop(second);
        drop(active);
    }
}

#[test]
#[ignore = "requires the SDK fixture drivers with prepare failure injection"]
fn failed_duplex_prepare_preserves_running_stream() {
    failed_duplex_preserves_existing("prepare");
}

#[test]
#[ignore = "requires the SDK fixture drivers with start failure injection"]
fn failed_duplex_start_preserves_running_stream() {
    failed_duplex_preserves_existing("start");
}

#[test]
#[ignore = "requires the SDK fixture drivers with restoration failure injection"]
fn failed_restoration_invalidates_existing_stream() {
    let _test = DRIVER_TEST.lock().unwrap();
    let host = cpal::host_from_id(cpal::HostId::Asio).unwrap();
    let id = device_id("ACACIA_ASIO_TEST_FLOAT64_DEVICE");
    let config = StreamConfig {
        channels: 2,
        sample_rate: 48000,
        buffer_size: BufferSize::Fixed(256),
    };
    let device = host.device_by_id(&id).unwrap();
    let frames = Arc::new(AtomicUsize::new(0));
    let failed = Arc::new(AtomicBool::new(false));
    let active = build_direction(&device, false, config, frames.clone(), failed.clone()).unwrap();
    active.play().unwrap();
    wait_for_frames(&frames, &failed);
    let failure = FixtureControl::new(FAILURE);
    failure.set("restore");
    let result = build_direction(
        &device,
        true,
        config,
        frames,
        Arc::new(AtomicBool::new(false)),
    );
    assert!(result.is_err());
    let deadline = Instant::now() + Duration::from_secs(2);
    while !failed.load(Ordering::Relaxed) {
        assert!(
            Instant::now() < deadline,
            "existing stream did not report failed restoration"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        matches!(active.buffer_size(), Err(error) if error.kind() == cpal::ErrorKind::StreamInvalidated)
    );
    drop(failure);
    drop(active);
}
