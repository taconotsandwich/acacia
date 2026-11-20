use super::*;

fn timestamp(delay: Duration) -> cpal::OutputStreamTimestamp {
    let callback = cpal::StreamInstant::from_millis(1000);
    cpal::OutputStreamTimestamp {
        callback,
        playback: callback + delay,
    }
}

fn render<T: cpal::SizedSample>(
    consumer: &DeviceConsumer,
    port: u64,
    adapter: &mut convert::FormatAdapter,
    samples: &mut [T],
    timestamp: cpal::OutputStreamTimestamp,
) {
    let mut pcm = acacia_audio_device::device_pcm::DevicePcm::new(
        adapter.destination.channels,
        T::FORMAT,
        Some(&consumer.memory),
    )
    .unwrap();
    let len = samples.len();
    // SAFETY: the sample slice outlives the callback and determines its format
    // and length.
    let mut data = unsafe { cpal::Data::from_parts(samples.as_mut_ptr().cast(), len, T::FORMAT) };
    let memory = measure_memory_operations(|| {
        assert_eq!(
            consumer.render_pcm(port, adapter, &mut pcm, &mut data, timestamp),
            0
        );
    });
    assert_eq!((memory.allocations, memory.deallocations), (0, 0));
}

#[test]
fn playback_timestamps_add_backend_delay_in_mixer_frames() {
    for rate in [24_000, 48_000, 96_000] {
        let (mut producer, consumer, _sender, _control, clock) = bridge();
        let mut adapter = convert::FormatAdapter::new(
            consumer.format,
            crate::AudioPcmFormat {
                sample_rate: rate,
                channels: 1,
            },
            &consumer.mix_layout,
            &consumer.memory,
        )
        .unwrap();
        // Prepare enough PCM for the resampler's filter lookahead.
        consumer.prepare_callback(&mut producer, 256).unwrap();
        let prepared = clock.output_latency_frames() - 8;
        consumer.activate(
            71,
            acacia_audio_device::session::Session::for_clock(&clock).device_epoch(),
        );
        // Every device rate consumes the same four mixer frames.
        let mut output = vec![0.0_f32; (rate / 12_000) as usize];
        render(
            &consumer,
            71,
            &mut adapter,
            &mut output,
            timestamp(Duration::from_millis(2)),
        );
        producer.pump();
        assert_eq!(clock.current_samples(), 4);
        // Consuming four prepared frames and adding their device duration cancel.
        assert_eq!(
            clock.output_latency_frames(),
            prepared + 96,
            "device rate {rate}"
        );
    }
}

fn large_callbacks<T: cpal::SizedSample>() -> Vec<u64> {
    let (mut producer, consumer, _sender, _control, clock) = bridge();
    let mut adapter = convert::FormatAdapter::new(
        consumer.format,
        consumer.format,
        &consumer.mix_layout,
        &consumer.memory,
    )
    .unwrap();
    consumer.prepare_callback(&mut producer, 3079).unwrap();
    consumer.activate(
        72,
        acacia_audio_device::session::Session::for_clock(&clock).device_epoch(),
    );
    let mut output = vec![T::EQUILIBRIUM; 3079];
    let mut latencies = Vec::new();
    for cycle in 1..=4 {
        render(
            &consumer,
            72,
            &mut adapter,
            &mut output,
            timestamp(Duration::from_millis(2)),
        );
        producer.pump();
        assert_eq!(clock.current_samples(), cycle * 3079);
        latencies.push(clock.output_latency_frames());
    }
    latencies
}

#[test]
fn converted_chunks_count_the_entire_device_callback_and_refill_it() {
    let expected = large_callbacks::<f32>();
    assert!(expected.iter().all(|frames| *frames >= 3 * 3079 + 96));
    assert_eq!(large_callbacks::<i16>(), expected);
    assert_eq!(large_callbacks::<f64>(), expected);
}

#[test]
fn replacement_discards_latency_from_the_old_callback() {
    let (mut producer, consumer, _sender, _control, clock) = bridge();
    let mut adapter = convert::FormatAdapter::new(
        consumer.format,
        consumer.format,
        &consumer.mix_layout,
        &consumer.memory,
    )
    .unwrap();
    producer.pump();
    consumer.activate(
        73,
        acacia_audio_device::session::Session::for_clock(&clock).device_epoch(),
    );
    render(
        &consumer,
        73,
        &mut adapter,
        &mut [0.0_f32; 4],
        timestamp(Duration::from_millis(100)),
    );
    producer.pump();
    assert_eq!(clock.output_latency_frames(), 16 + 4800);
    consumer.activate(
        74,
        acacia_audio_device::session::Session::for_clock(&clock).device_epoch(),
    );
    render(
        &consumer,
        73,
        &mut adapter,
        &mut [0.0_f32; 4],
        timestamp(Duration::from_secs(1)),
    );
    producer.pump();
    assert_eq!(clock.current_samples(), 4);
    assert_eq!(clock.output_latency_frames(), 16);
    render(
        &consumer,
        74,
        &mut adapter,
        &mut [0.0_f32; 4],
        timestamp(Duration::from_millis(1)),
    );
    producer.pump();
    assert_eq!(clock.output_latency_frames(), 16 + 4 + 48);
}

#[test]
fn past_playback_timestamp_uses_zero_backend_delay() {
    let (mut producer, consumer, _sender, _control, clock) = bridge();
    let mut adapter = convert::FormatAdapter::new(
        consumer.format,
        consumer.format,
        &consumer.mix_layout,
        &consumer.memory,
    )
    .unwrap();
    producer.pump();
    consumer.activate(
        75,
        acacia_audio_device::session::Session::for_clock(&clock).device_epoch(),
    );
    let mut time = timestamp(Duration::ZERO);
    time.playback -= Duration::from_millis(1);
    render(&consumer, 75, &mut adapter, &mut [0.0_f32; 4], time);
    producer.pump();
    assert_eq!(clock.output_latency_frames(), 16);
}

#[test]
fn manual_rendering_clears_backend_delay_before_realtime_resumes() {
    let (mut producer, consumer, _sender, _control, clock) = bridge();
    let mut adapter = convert::FormatAdapter::new(
        consumer.format,
        consumer.format,
        &consumer.mix_layout,
        &consumer.memory,
    )
    .unwrap();
    producer.pump();
    consumer.activate(
        76,
        acacia_audio_device::session::Session::for_clock(&clock).device_epoch(),
    );
    render(
        &consumer,
        76,
        &mut adapter,
        &mut [0.0_f32; 4],
        timestamp(Duration::from_millis(100)),
    );
    producer.pump();
    assert_eq!(clock.output_latency_frames(), 4816);
    clock.set_manual_output(true);
    consumer
        .render_manual(&mut producer, &mut [0.0; 4])
        .unwrap();
    assert_eq!(clock.output_latency_frames(), 0);
    clock.set_manual_output(false);
    producer.pump();
    assert_eq!(clock.output_latency_frames(), 20);
}

#[test]
fn output_pcm_uses_the_runtime_budget_and_preserves_replacement_state_on_refusal() {
    let (mut producer, consumer, _sender, control, clock) = bridge();
    let mut adapter = convert::FormatAdapter::new(
        consumer.format,
        consumer.format,
        &consumer.mix_layout,
        &consumer.memory,
    )
    .unwrap();
    let before = control.memory.usage(None).reserved_bytes;
    let streams = control
        .memory
        .usage(Some(acacia_audio_core::AudioMemoryCategory::Streams))
        .reserved_bytes;
    control
        .memory
        .set_limit(
            Some(acacia_audio_core::AudioMemoryCategory::Streams),
            streams,
        )
        .unwrap();
    let error =
        match acacia_audio_device::device_pcm::DevicePcm::new(1, cpal::SampleFormat::I16, Some(&consumer.memory))
        {
            Err(error @ acacia_audio_core::AudioError::MemoryBudget { .. }) => error,
            _ => panic!("replacement conversion must use the runtime budget"),
        };
    assert_eq!(
        build::preparation_error(error).kind(),
        cpal::ErrorKind::BackendError
    );
    assert_eq!(control.memory.usage(None).reserved_bytes, before);
    producer.pump();
    consumer.activate(
        81,
        acacia_audio_device::session::Session::for_clock(&clock).device_epoch(),
    );
    assert_eq!(consumer.render(81, &mut adapter, &mut [0.0; 8]), 0);
    assert_eq!(clock.current_samples(), 8);
}
