use std::sync::atomic::{AtomicUsize, Ordering};

use cpal::BufferSize;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

use super::super::fake::{F32, F64, I16, Model, Rig, STEREO, UNSETTLED, config, play, record, refusal};
use super::super::realtime::selector;
use super::*;

const PATIENCE: Duration = Duration::from_secs(10);

fn duplex(settle: Duration) -> Rig {
    Rig::new(settle, [Model::new("A", F32), Model::new("B", F64)])
}

#[test]
fn input_and_output_share_one_loaded_driver() {
    let rig = duplex(UNSETTLED);
    let device = rig.device("A");
    rig.calls();
    let (output, _errors) = play(&device, STEREO, 0.25_f32).unwrap();
    assert_eq!(rig.calls(), ["load A", "create 0+2x256", "start"]);
    output.play().unwrap();
    let (input, _errors, heard) = record::<f32>(&device, STEREO).unwrap();
    assert_eq!(rig.calls(), ["stop", "dispose", "create 2+2x256", "start"]);
    input.play().unwrap();
    for half in [0, 1] {
        rig.capture(0, half, &0.5_f32.to_le_bytes().repeat(256));
        rig.capture(1, half, &(-0.5_f32).to_le_bytes().repeat(256));
        rig.switch(half as i32);
        assert_eq!(*heard.lock().unwrap(), [0.5, -0.5].repeat(256));
        assert_eq!(rig.played(0, half), 0.25_f32.to_le_bytes());
        assert_eq!(rig.played(1, half), 0.25_f32.to_le_bytes());
        heard.lock().unwrap().clear();
    }
    assert_eq!(output.buffer_size(), Ok(256));
    drop(output);
    assert_eq!(rig.calls(), [""; 0], "the input plays on");
    drop(input);
    assert_eq!(rig.calls(), ["stop", "dispose", "unload"]);
}

#[test]
fn a_narrower_stream_joins_without_a_restart() {
    let rig = duplex(UNSETTLED);
    let device = rig.device("A");
    let (first, _errors) = play(&device, STEREO, 0.5_f32).unwrap();
    rig.calls();
    let mono = config(1, 48_000, BufferSize::Fixed(256));
    let (second, _errors) = play(&device, mono, 0.25_f32).unwrap();
    assert_eq!(rig.calls(), [""; 0]);
    first.play().unwrap();
    second.play().unwrap();
    rig.switch(0);
    assert_eq!(rig.played(0, 0), 0.75_f32.to_le_bytes());
    assert_eq!(rig.played(1, 0), 0.5_f32.to_le_bytes());
    first.pause().unwrap();
    rig.switch(1);
    assert_eq!(rig.played(0, 1), 0.25_f32.to_le_bytes());
    assert_eq!(rig.played(1, 1), 0.0_f32.to_le_bytes());
    drop(second);
    rig.switch(0);
    assert_eq!(rig.played(0, 0), 0.0_f32.to_le_bytes());
}

#[test]
fn float64_drivers_play_and_record() {
    let rig = duplex(UNSETTLED);
    let device = rig.device("B");
    let (output, _errors) = play(&device, STEREO, 0.25_f64).unwrap();
    let (input, _errors, heard) = record::<f64>(&device, STEREO).unwrap();
    output.play().unwrap();
    input.play().unwrap();
    rig.capture(1, 0, &0.5_f64.to_le_bytes().repeat(256));
    rig.switch(0);
    assert_eq!(rig.played(1, 0), 0.25_f64.to_le_bytes());
    assert_eq!(heard.lock().unwrap()[1], 0.5);
    assert_eq!(heard.lock().unwrap().len(), 512);
}

#[test]
fn streams_the_running_driver_cannot_carry_leave_it_alone() {
    let rig = duplex(UNSETTLED);
    let (first, second) = (rig.device("A"), rig.device("B"));
    let running = config(2, 48_000, BufferSize::Fixed(512));
    let (output, errors) = play(&first, running, 0.5_f32).unwrap();
    output.play().unwrap();
    rig.calls();
    for refused in [
        config(3, 48_000, BufferSize::Default),
        config(2, 44_100, BufferSize::Default),
        config(2, 48_000, BufferSize::Fixed(256)),
    ] {
        assert_eq!(refusal(play(&first, refused, 0.0_f32)), ErrorKind::UnsupportedConfig);
        assert_eq!(refusal(record::<f32>(&first, refused)), ErrorKind::UnsupportedConfig);
    }
    assert_eq!(refusal(play(&first, STEREO, 0_i16)), ErrorKind::UnsupportedConfig);
    assert_eq!(refusal(play(&second, STEREO, 0.0_f64)), ErrorKind::DeviceBusy);
    assert_eq!(rig.calls(), [""; 0]);
    let (input, ..) = record::<f32>(&first, STEREO).unwrap();
    assert_eq!(input.buffer_size(), Ok(512), "the default is the running size");
    rig.switch(0);
    assert_eq!(rig.played(0, 0), 0.5_f32.to_le_bytes());
    assert!(errors.try_recv().is_err());
}

#[test]
fn configs_without_channels_rate_or_frames_are_invalid() {
    let rig = duplex(UNSETTLED);
    let device = rig.device("A");
    rig.calls();
    for invalid in [
        config(0, 48_000, BufferSize::Default),
        config(2, 0, BufferSize::Default),
        config(2, 48_000, BufferSize::Fixed(0)),
    ] {
        assert_eq!(refusal(play(&device, invalid, 0.0_f32)), ErrorKind::InvalidInput);
    }
    assert_eq!(rig.calls(), [""; 0]);
}

#[test]
fn a_new_session_sets_the_rate_and_a_refused_one_unloads() {
    let rig = duplex(UNSETTLED);
    let device = rig.device("A");
    rig.calls();
    let slow = config(1, 44_100, BufferSize::Fixed(128));
    let (output, _errors) = play(&device, slow, 0.0_f32).unwrap();
    assert_eq!(rig.calls(), ["load A", "rate 44100", "create 0+1x128", "start"]);
    drop(output);
    rig.calls();
    let unknown = config(2, 96_000, BufferSize::Default);
    assert_eq!(refusal(play(&device, unknown, 0.0_f32)), ErrorKind::UnsupportedConfig);
    assert_eq!(rig.calls(), ["load A", "unload"]);
    rig.machine().failing_starts = 1;
    assert_eq!(refusal(play(&device, slow, 0.0_f32)), ErrorKind::BackendError);
    let undone = ["load A", "create 0+1x128", "start", "stop", "dispose", "unload"];
    assert_eq!(rig.calls(), undone);
    rig.machine().null_buffers = true;
    assert_eq!(refusal(play(&device, slow, 0.0_f32)), ErrorKind::BackendError);
    assert_eq!(rig.calls(), ["load A", "create 0+1x128", "stop", "dispose", "unload"]);
}

#[test]
fn a_refused_direction_gives_the_running_stream_its_buffers_back() {
    let no_buffers = ["stop", "dispose", "create 2+2x256", "create 0+2x256", "start"];
    let no_start = [
        "stop",
        "dispose",
        "create 2+2x256",
        "start",
        "stop",
        "dispose",
        "create 0+2x256",
        "start",
    ];
    for (failing_creates, failing_starts, restored) in [(1, 0, &no_buffers[..]), (0, 1, &no_start[..])] {
        let rig = duplex(UNSETTLED);
        let device = rig.device("A");
        let (output, errors) = play(&device, STEREO, 0.5_f32).unwrap();
        output.play().unwrap();
        rig.calls();
        rig.machine().failing_creates = failing_creates;
        rig.machine().failing_starts = failing_starts;
        assert_eq!(refusal(record::<f32>(&device, STEREO)), ErrorKind::BackendError);
        assert_eq!(rig.calls(), restored);
        assert_eq!(output.buffer_size(), Ok(256));
        rig.switch(0);
        assert_eq!(rig.played(1, 0), 0.5_f32.to_le_bytes());
        assert!(errors.try_recv().is_err());
        assert!(record::<f32>(&device, STEREO).is_ok());
    }
}

#[test]
fn a_driver_that_cannot_be_restored_ends_its_streams() {
    for (failing_creates, failing_starts) in [(2, 0), (0, 2)] {
        let rig = duplex(Duration::ZERO);
        let device = rig.device("A");
        let (output, errors) = play(&device, STEREO, 0.5_f32).unwrap();
        rig.machine().failing_creates = failing_creates;
        rig.machine().failing_starts = failing_starts;
        assert_eq!(refusal(record::<f32>(&device, STEREO)), ErrorKind::BackendError);
        assert_eq!(errors.recv_timeout(PATIENCE), Ok(ErrorKind::StreamInvalidated));
        assert_eq!(output.buffer_size(), Err(Error::new(ErrorKind::StreamInvalidated)));
        assert_eq!(refusal(record::<f32>(&device, STEREO)), ErrorKind::StreamInvalidated);
        drop(output);
        assert!(record::<f32>(&device, STEREO).is_ok());
    }
}

#[test]
fn every_change_of_the_driver_ends_both_directions_once() {
    type Change = fn(&Rig);
    let changes: [(&str, Change); 4] = [
        ("reset", |rig| {
            rig.message(selector::RESET_REQUEST);
        }),
        ("resync", |rig| {
            rig.message(selector::RESYNC_REQUEST);
        }),
        ("buffer", |rig| {
            rig.message(selector::BUFFER_SIZE_CHANGE);
        }),
        ("rate", |rig| rig.registry.realtime.sample_rate_changed(44_100.0)),
    ];
    for (name, change) in changes {
        let rig = duplex(Duration::from_millis(20));
        let device = rig.device("A");
        let (output, output_errors) = play(&device, STEREO, 0.5_f32).unwrap();
        let (input, input_errors, heard) = record::<f32>(&device, STEREO).unwrap();
        output.play().unwrap();
        input.play().unwrap();
        change(&rig);
        change(&rig);
        for errors in [&output_errors, &input_errors] {
            let told = errors.recv_timeout(PATIENCE);
            assert_eq!(told, Ok(ErrorKind::StreamInvalidated), "{name}");
        }
        for refused in [output.play(), input.pause(), output.buffer_size().map(drop)] {
            assert_eq!(refusal(refused), ErrorKind::StreamInvalidated, "{name}");
        }
        rig.switch(0);
        assert_eq!(rig.played(0, 0), 0.0_f32.to_le_bytes(), "{name}");
        assert!(heard.lock().unwrap().is_empty(), "{name}");
        drop(output);
        let blocked = play(&device, STEREO, 0.5_f32);
        assert_eq!(refusal(blocked), ErrorKind::StreamInvalidated, "{name}");
        assert!(output_errors.try_recv().is_err() && input_errors.try_recv().is_err());
        drop(input);
        let reopened = play(&device, STEREO, 0.5_f32).unwrap();
        assert_eq!(reopened.0.buffer_size(), Ok(256), "{name}");
    }
}

#[test]
fn a_reset_plays_on_until_the_driver_settles() {
    let rig = duplex(UNSETTLED);
    let (output, errors) = play(&rig.device("A"), STEREO, 0.5_f32).unwrap();
    output.play().unwrap();
    rig.message(selector::RESET_REQUEST);
    rig.switch(0);
    assert_eq!(rig.played(0, 0), 0.5_f32.to_le_bytes());
    assert_eq!(output.buffer_size(), Ok(256));
    rig.message(selector::BUFFER_SIZE_CHANGE);
    rig.switch(1);
    assert_eq!(rig.played(0, 1), 0.0_f32.to_le_bytes());
    assert_eq!(refusal(output.buffer_size()), ErrorKind::StreamInvalidated);
    assert!(errors.try_recv().is_err());
}

#[test]
fn a_change_of_a_closed_session_does_not_end_the_next_one() {
    let rig = duplex(UNSETTLED);
    let device = rig.device("A");
    let id = || wait(&rig.registry.control).session.as_ref().unwrap().id;
    let (first, _errors) = play(&device, STEREO, 0.5_f32).unwrap();
    let old = id();
    drop(first);
    let (second, errors) = play(&device, STEREO, 0.5_f32).unwrap();
    rig.registry.invalidate(old, "old");
    assert_eq!(second.buffer_size(), Ok(256));
    assert!(errors.try_recv().is_err());
    rig.registry.invalidate(id(), "current");
    assert_eq!(errors.try_recv(), Ok(ErrorKind::StreamInvalidated));
}

#[test]
fn a_stream_may_be_closed_from_its_error_callback() {
    let rig = duplex(Duration::ZERO);
    let device = rig.device("A");
    let own = Arc::new(Mutex::new(None));
    let (closed, done) = std::sync::mpsc::channel();
    let handle = own.clone();
    let stream = device.build_output_stream(
        STEREO,
        |data: &mut [f32], _: &_| data.fill(0.5),
        move |_| {
            drop(wait(&handle).take());
            let _ = closed.send(());
        },
        None,
    );
    *wait(&own) = Some(stream.unwrap());
    rig.message(selector::RESET_REQUEST);
    assert_eq!(done.recv_timeout(PATIENCE), Ok(()));
    assert!(play(&device, STEREO, 0.5_f32).is_ok());
}

#[test]
fn an_overload_is_an_xrun_of_the_playing_streams() {
    let rig = duplex(Duration::ZERO);
    let device = rig.device("A");
    let (paused, paused_errors) = play(&device, STEREO, 0.5_f32).unwrap();
    let (playing, errors) = play(&device, STEREO, 0.5_f32).unwrap();
    playing.play().unwrap();
    rig.message(selector::OVERLOAD);
    assert_eq!(errors.recv_timeout(PATIENCE), Ok(ErrorKind::Xrun));
    assert!(paused_errors.try_recv().is_err());
    assert_eq!(paused.buffer_size(), Ok(256));
}

#[test]
fn a_panicking_callback_ends_the_streams_and_not_the_process() {
    let rig = duplex(Duration::ZERO);
    let device = rig.device("A");
    let (errors, told) = std::sync::mpsc::channel();
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = calls.clone();
    let stream = device
        .build_output_stream(
            STEREO,
            move |_: &mut [f32], _: &_| {
                counted.fetch_add(1, Ordering::Relaxed);
                panic!("a callback of a test");
            },
            move |error: Error| {
                let _ = errors.send(error.kind());
            },
            None,
        )
        .unwrap();
    stream.play().unwrap();
    rig.switch(0);
    rig.switch(1);
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    assert_eq!(told.recv_timeout(PATIENCE), Ok(ErrorKind::StreamInvalidated));
    drop(stream);
    assert!(play(&device, STEREO, 0.5_f32).is_ok());
}

#[test]
fn a_buffer_is_served_once_and_signalled_after_its_outputs() {
    let rig = duplex(UNSETTLED);
    let (output, _errors) = play(&rig.device("A"), STEREO, 0.5_f32).unwrap();
    output.play().unwrap();
    let signalled = AtomicUsize::new(0);
    for (half, expected) in [(-1, 0), (2, 0), (0, 1), (0, 1), (1, 2), (0, 3)] {
        rig.registry.realtime.buffer_switch(half, || {
            assert_eq!(rig.played(0, half as usize), 0.5_f32.to_le_bytes());
            signalled.fetch_add(1, Ordering::Relaxed);
        });
        assert_eq!(signalled.load(Ordering::Relaxed), expected, "{half}");
    }
    drop(output);
    rig.registry
        .realtime
        .buffer_switch(1, || panic!("no buffers are left to finish"));
}

#[test]
fn the_callback_thread_allocates_nothing() {
    let rig = duplex(UNSETTLED);
    let device = rig.device("A");
    let output = |value: f32| {
        let stream = device
            .build_output_stream(STEREO, move |data: &mut [f32], _: &_| data.fill(value), |_| {}, None)
            .unwrap();
        stream.play().unwrap();
        stream
    };
    let heard = Arc::new(AtomicUsize::new(0));
    let sink = heard.clone();
    let input = device
        .build_input_stream(
            STEREO,
            move |data: &[f32], _: &_| {
                sink.fetch_add(data.len(), Ordering::Relaxed);
            },
            |_| {},
            None,
        )
        .unwrap();
    input.play().unwrap();
    let _outputs = [output(0.5), output(0.25)];
    let ((), allocations) = acacia_benchmark_support::allocations_during(|| {
        for half in [0, 1, 0, 1] {
            rig.switch(half);
        }
        rig.message(selector::LATENCIES_CHANGED);
        rig.message(selector::OVERLOAD);
        rig.message(selector::RESET_REQUEST);
        rig.registry.realtime.sample_rate_changed(44_100.0);
    });
    assert_eq!(allocations, 0);
    assert_eq!(heard.load(Ordering::Relaxed), 4 * 512);
    assert_eq!(rig.played(0, 1), 0.75_f32.to_le_bytes());
}

#[test]
fn stream_times_carry_the_latencies_and_never_go_back() {
    let rig = duplex(UNSETTLED);
    rig.machine().latencies = (480, 960);
    let device = rig.device("A");
    let times = Arc::new(Mutex::new(Vec::new()));
    let sink = times.clone();
    let output = device
        .build_output_stream(
            STEREO,
            move |_: &mut [f32], info: &cpal::OutputCallbackInfo| sink.lock().unwrap().push(info.timestamp()),
            |_| {},
            None,
        )
        .unwrap();
    output.play().unwrap();
    let before = output.now();
    rig.switch(0);
    rig.machine().latencies = (0, 0);
    rig.message(selector::LATENCIES_CHANGED);
    rig.registry.serve_notices();
    rig.switch(1);
    let times = times.lock().unwrap();
    assert!(times[0].callback >= before && times[1].callback <= output.now());
    let lead = times[0].playback.duration_since(times[0].callback);
    assert_eq!(lead, Duration::from_millis(20));
    let second = times[1].playback;
    assert_eq!(second, times[0].playback.max(times[1].callback));
}

#[test]
fn captures_date_from_before_their_callback() {
    let rig = duplex(UNSETTLED);
    rig.machine().latencies = (48, 0);
    let time = Arc::new(Mutex::new(None));
    let sink = time.clone();
    let input = rig
        .device("A")
        .build_input_stream(
            STEREO,
            move |_: &[f32], info: &cpal::InputCallbackInfo| *sink.lock().unwrap() = Some(info.timestamp()),
            |_| {},
            None,
        )
        .unwrap();
    input.play().unwrap();
    std::thread::sleep(Duration::from_millis(2));
    rig.switch(0);
    let time = time.lock().unwrap().unwrap();
    assert_eq!(time.callback.duration_since(time.capture), Duration::from_millis(1));
}

#[test]
fn a_driver_carries_a_bounded_number_of_streams() {
    let rig = duplex(UNSETTLED);
    let device = rig.device("A");
    let mut streams: Vec<_> = (0..MAX_STREAMS)
        .map(|_| play(&device, STEREO, 0.0_f32).unwrap())
        .collect();
    assert_eq!(refusal(play(&device, STEREO, 0.0_f32)), ErrorKind::ResourceExhausted);
    streams.swap_remove(3);
    assert!(play(&device, STEREO, 0.0_f32).is_ok());
}

#[test]
fn listing_passes_over_drivers_that_cannot_be_used() {
    let broken = Model {
        broken: true,
        ..Model::new("Broken", F32)
    };
    let silent = Model {
        sizes: [0; 4],
        ..Model::new("No buffers", F32)
    };
    let twin = Model::new("A", I16);
    let models = [broken, silent, Model::new("A", F32), twin, Model::new("B", F64)];
    let rig = Rig::new(UNSETTLED, models);
    assert_eq!(rig.names(), ["A", "B"]);
    rig.calls();
    let (output, _errors) = play(&rig.device("B"), STEREO, 0.0_f64).unwrap();
    rig.calls();
    assert_eq!(rig.names(), ["A", "B"]);
    assert_eq!(rig.calls(), [""; 0], "a running driver keeps the others unloaded");
    rig.machine().models.push(Model::new("Later", F32));
    assert_eq!(rig.names(), ["A", "B"]);
    drop(output);
    assert_eq!(rig.names(), ["A", "B", "Later"]);
    for model in &mut rig.machine().models[2..4] {
        model.broken = true;
    }
    assert_eq!(rig.names(), ["B", "Later"]);
    let (_output, _errors) = play(&rig.device("B"), STEREO, 0.0_f64).unwrap();
    assert_eq!(rig.names(), ["B", "Later"], "a broken driver is forgotten");
}

#[test]
fn the_default_device_is_the_running_driver_or_the_first_that_fits() {
    let deaf = Model {
        inputs: Vec::new(),
        ..Model::new("Outputs", F32)
    };
    let rig = Rig::new(UNSETTLED, [deaf, Model::new("Both", F32), Model::new("Last", F32)]);
    let host = rig.host();
    let name = |device: Option<super::super::host::Device<_>>| device.unwrap().to_string();
    assert_eq!(name(host.default_output_device()), "Outputs");
    assert_eq!(rig.calls(), ["load Outputs", "unload"]);
    assert_eq!(name(host.default_input_device()), "Both");
    let (_output, _errors) = play(&rig.device("Last"), STEREO, 0.0_f32).unwrap();
    assert_eq!(name(host.default_output_device()), "Last");
    assert_eq!(name(host.default_input_device()), "Last");
}

#[test]
fn probing_reads_what_streams_can_use() {
    let info = |model: Model| {
        let rig = Rig::new(UNSETTLED, [model]);
        rig.registry.info("A").map(|(_, info)| info)
    };
    let mixed = Model {
        inputs: vec![I16, I16, F32, I16],
        outputs: vec![32, F32],
        rate: 50_000.0,
        ..Model::new("A", F32)
    };
    let mixed = info(mixed).unwrap();
    assert_eq!(mixed.side(Direction::Input).channels, 2);
    assert_eq!(mixed.side(Direction::Output), Side::default());
    assert_eq!((mixed.rate, &*mixed.rates), (50_000, &[44_100, 48_000, 50_000][..]));
    let unclocked = |rates: &[SampleRate]| {
        info(Model {
            rate: 0.0,
            rates: rates.into(),
            ..Model::new("A", F32)
        })
        .map(|info| info.rate)
    };
    assert_eq!(unclocked(&[44_100, 48_000]), Some(48_000));
    assert_eq!(unclocked(&[44_100, 96_000]), Some(44_100));
    assert_eq!(unclocked(&[]), None);
}

#[test]
fn rates_round_to_whole_hertz_and_nonsense_is_none() {
    for (rate, whole) in [
        (48_000.4, Some(48_000)),
        (0.5, Some(1)),
        (0.4, None),
        (-1.0, None),
        (f64::NAN, None),
        (f64::INFINITY, None),
        (f64::from(u32::MAX), Some(u32::MAX)),
        (f64::from(u32::MAX) + 1.0, None),
    ] {
        assert_eq!(whole_rate(rate), whole, "{rate}");
    }
}

#[test]
fn nothing_keeps_an_unused_registry_alive() {
    let rig = duplex(UNSETTLED);
    drop(play(&rig.device("A"), STEREO, 0.5_f32).unwrap());
    let registry = Arc::downgrade(&rig.registry);
    drop(rig);
    let start = Instant::now();
    while registry.strong_count() > 0 && start.elapsed() < PATIENCE {
        std::thread::yield_now();
    }
    assert_eq!(registry.strong_count(), 0);
}
