use super::*;
use std::sync::atomic::AtomicU64;

fn loopback() -> FixtureControl {
    let control = FixtureControl::new(FAILURE);
    control.set("loopback");
    control
}

fn config() -> StreamConfig {
    StreamConfig {
        channels: 2,
        sample_rate: 48000,
        buffer_size: BufferSize::Fixed(256),
    }
}

fn output(device: &cpal::Device, value: f64, failed: Arc<AtomicBool>) -> cpal::Stream {
    device
        .build_output_stream(
            config(),
            move |data: &mut [f64], _| data.fill(value),
            move |_| failed.store(true, Ordering::Relaxed),
            None,
        )
        .unwrap()
}

fn input(device: &cpal::Device, observed: Arc<AtomicU64>, failed: Arc<AtomicBool>) -> cpal::Stream {
    device
        .build_input_stream(
            config(),
            move |data: &[f64], _| {
                observed.store(data[0].to_bits(), Ordering::Release);
            },
            move |_| failed.store(true, Ordering::Relaxed),
            None,
        )
        .unwrap()
}

fn expect_sample(observed: &AtomicU64, failed: &AtomicBool, expected: f64) {
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        assert!(!failed.load(Ordering::Relaxed), "ASIO stream failed");
        let sample = f64::from_bits(observed.load(Ordering::Acquire));
        if (sample - expected).abs() < 1.0e-8 {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "expected native PCM {expected}, received {sample}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
#[ignore = "requires the SDK Float64 ASIO fixture with PCM loopback"]
fn paused_and_dropped_output_silences_native_buffers_while_capture_runs() {
    let _test = DRIVER_TEST.lock().unwrap();
    let _loopback = loopback();
    let host = cpal::host_from_id(cpal::HostId::Asio).unwrap();
    let device = host
        .device_by_id(&device_id("ACACIA_ASIO_TEST_FLOAT64_DEVICE"))
        .unwrap();
    let failed = Arc::new(AtomicBool::new(false));
    let observed = Arc::new(AtomicU64::new(f64::NAN.to_bits()));
    let output = output(&device, 0.25, failed.clone());
    let input = input(&device, observed.clone(), failed.clone());
    input.play().unwrap();
    output.play().unwrap();
    expect_sample(&observed, &failed, 0.25);
    output.pause().unwrap();
    expect_sample(&observed, &failed, 0.0);
    output.play().unwrap();
    expect_sample(&observed, &failed, 0.25);
    drop(output);
    expect_sample(&observed, &failed, 0.0);
    drop(input);
}

#[test]
#[ignore = "requires the SDK Float64 ASIO fixture with PCM loopback"]
fn distinct_device_handles_mix_into_one_native_output() {
    let _test = DRIVER_TEST.lock().unwrap();
    let _loopback = loopback();
    let host = cpal::host_from_id(cpal::HostId::Asio).unwrap();
    let id = device_id("ACACIA_ASIO_TEST_FLOAT64_DEVICE");
    let first_device = host.device_by_id(&id).unwrap();
    let second_device = host.device_by_id(&id).unwrap();
    let failed = Arc::new(AtomicBool::new(false));
    let observed = Arc::new(AtomicU64::new(f64::NAN.to_bits()));
    let first = output(&first_device, 0.25, failed.clone());
    let second = output(&second_device, 0.5, failed.clone());
    let input = input(&first_device, observed.clone(), failed.clone());
    input.play().unwrap();
    first.play().unwrap();
    second.play().unwrap();
    expect_sample(&observed, &failed, 0.75);
    first.pause().unwrap();
    expect_sample(&observed, &failed, 0.5);
    first.play().unwrap();
    expect_sample(&observed, &failed, 0.75);
    drop(second);
    expect_sample(&observed, &failed, 0.25);
    drop(first);
    expect_sample(&observed, &failed, 0.0);
    drop(input);
}
