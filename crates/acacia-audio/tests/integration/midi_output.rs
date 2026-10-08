use acacia_app::App;
use acacia_audio::{
    AudioClip, AudioConfig, AudioMixer, AudioPlugin, AudioState, MidiArticulation, MidiBankOptions,
    MidiEnvelope, MidiInstrument, MidiMessage, MidiRegion, MidiSampleBank, MidiSampleLoop,
    MidiSampleOptions, MidiSamplerOptions, PlayOptions,
};
use acacia_loader::AssetLoaderPlugin;
use std::time::{Duration, Instant};

fn bank(rate: u32) -> MidiSampleBank {
    let frames = 256;
    let samples = (0..frames)
        .map(|frame| (frame as f32 * std::f32::consts::TAU / frames as f32).sin() * 0.25)
        .collect::<Vec<_>>();
    MidiSampleBank::new(
        &acacia_audio::AudioMemory::default(),
        vec![AudioClip::buffered(
            samples.into(),
            rate,
            1,
            frames,
            frames as f64 / f64::from(rate),
        )],
        vec![MidiInstrument {
            bank: 0,
            program: 0,
            drums: false,
            name: "acceptance tone".into(),
            regions: vec![MidiRegion {
                keys: Default::default(),
                velocities: Default::default(),
                sample: 0,
                sample_options: MidiSampleOptions {
                    loop_region: Some(MidiSampleLoop {
                        start_frame: 0,
                        length_frames: frames,
                    }),
                    ..Default::default()
                },
                key_group: 0,
                self_non_exclusive: false,
                articulation: None,
            }],
            articulation: MidiArticulation {
                amplitude: MidiEnvelope {
                    attack_seconds: 0.01,
                    release_seconds: 0.05,
                    ..Default::default()
                },
                ..Default::default()
            },
        }],
        MidiBankOptions::default(),
    )
    .unwrap()
}

fn run(app: &mut App, duration: Duration) {
    let end = Instant::now() + duration;
    while Instant::now() < end {
        app.update();
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
#[ignore = "opens the default audio output and plays a quiet chord for six seconds"]
fn default_sampler_polyphony_reaches_the_device_without_starvation() {
    let config = AudioConfig::default();
    let rate = config.sample_rate;
    let mut app = App::new();
    app.add_resource(config);
    app.add_plugin(AssetLoaderPlugin).add_plugin(AudioPlugin);
    let format = app
        .world
        .resource::<AudioState>()
        .output_format()
        .cloned()
        .expect("a working default audio output is required");
    let clock = app.world.resource::<AudioState>().clock_handle();
    assert_eq!(
        clock.sample_rate(),
        rate,
        "the configured mixer clock stays fixed"
    );
    run(&mut app, Duration::from_millis(250));
    assert!(clock.current_samples() > 0, "the output clock must advance");
    let bank = bank(rate);
    let options = MidiSamplerOptions::default();
    let notes = options.max_voices;
    let before = app.world.resource::<AudioState>().diagnostics();
    let start = clock.current_samples() + u64::from(rate) / 5;
    let voice = app
        .world
        .resource_mut::<AudioState>()
        .play_midi(
            &bank,
            None,
            options,
            &PlayOptions {
                volume: 0.1 / f32::from(notes),
                start_at: Some(start.into()),
                ..Default::default()
            },
        )
        .unwrap();
    let monitor = {
        let state = app.world.resource::<AudioState>();
        for note in 0..notes as u8 {
            state
                .send_midi(
                    voice,
                    MidiMessage::new(&[0x90, 36 + note, 100]).unwrap(),
                    start,
                )
                .unwrap();
        }
        state.midi_sampler_monitor(voice).unwrap()
    };
    run(&mut app, Duration::from_secs(6));
    let status = monitor.read();
    let after = app.world.resource::<AudioState>().diagnostics();
    let meter = app
        .world
        .resource::<AudioMixer>()
        .bus_meter(acacia_audio::BusId(0))
        .unwrap();
    eprintln!(
        "MIDI device={format:?}, notes={notes}, status={status:?}, diagnostics before={before:?}, after={after:?}, peak={} rms={}",
        meter.peak_level(),
        meter.rms_level()
    );
    app.world.resource::<AudioState>().key_off(voice).unwrap();
    run(&mut app, Duration::from_millis(250));
    let released = monitor.read();
    drop(app);
    assert_eq!(status.active_notes, u32::from(notes));
    assert_eq!(status.pending_messages, 0);
    assert_eq!(status.rejected_messages, 0);
    assert_eq!(status.late_messages, 0);
    assert_eq!(status.dropped_notes, 0);
    assert_eq!(status.unmapped_notes, 0);
    assert!(status.position_frames >= u64::from(rate) * 5);
    assert!(meter.peak_level().is_finite() && meter.peak_level() > 1e-6);
    assert_eq!(released.active_notes, 0);
    assert_eq!(after.commands_dropped, before.commands_dropped);
    assert_eq!(after.voices_rejected, before.voices_rejected);
    assert_eq!(after.reclaim_overflow, before.reclaim_overflow);
    assert_eq!(after.output_underrun_frames, before.output_underrun_frames);
    assert_eq!(after.output_starvations, before.output_starvations);
}
