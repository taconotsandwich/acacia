use acacia_app::App;
use acacia_audio::{
    Audio, AudioClip, AudioMixer, AudioMixerSettings, AudioPlayOptions, AudioPlugin, MidiArticulation, MidiBankOptions,
    MidiEnvelope, MidiInstrument, MidiMessage, MidiRegion, MidiSampleBank, MidiSampleLoop, MidiSampleOptions,
    MidiSamplerOptions, engine::AudioState,
};
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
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

pub struct Measurement {
    pub output_format: String,
    pub sample_rate: u32,
    pub notes: u64,
    pub elapsed: Option<Duration>,
    pub position_frames: u64,
    pub underrun_frames: u64,
    pub starvations: u64,
}

fn pump_until(app: &mut App, signal: &str, mut ready: impl FnMut() -> bool) {
    crate::workloads::wait_until(
        &format!("MIDI output never reached {signal}"),
        Some(SAMPLER_LOAD_PATIENCE),
        || {
            app.update();
            if ready() {
                return Some(());
            }

            None
        },
    )
}

pub fn run(timed: bool) -> Measurement {
    let config = AudioMixerSettings::default();
    let rate = config.sample_rate;
    let mut app = App::new();
    app.add_resource(config);
    app.add_plugin(AssetLoaderPlugin).add_plugin(AudioPlugin);
    let format = AudioState::of(&app.world.resource::<Audio>())
        .output_format()
        .cloned()
        .expect("a working default audio output is required");
    let clock = AudioState::of(&app.world.resource::<Audio>()).clock_handle();
    assert_eq!(clock.sample_rate(), rate, "the configured mixer clock stays fixed");
    let warm = clock.current_samples() + u64::from(rate) / 4;
    pump_until(&mut app, "the warmup sample position", || {
        clock.current_samples() >= warm
    });
    assert!(clock.current_samples() > 0, "the output clock must advance");
    let bank = bank(rate);
    let options = MidiSamplerOptions::default();
    let notes = options.max_voices;
    let before = AudioState::of(&app.world.resource::<Audio>()).diagnostics();
    let start = clock.current_samples() + u64::from(rate) / 5;
    let voice = AudioState::of_mut(&mut app.world.resource_mut::<Audio>())
        .play_midi(
            &bank,
            None,
            options,
            &AudioPlayOptions {
                volume: 0.1 / f32::from(notes),
                start_at: Some(start.into()),
                ..Default::default()
            },
        )
        .unwrap();
    let monitor = {
        let state_audio = app.world.resource::<Audio>();
        let state = AudioState::of(&state_audio);
        for note in 0..notes as u8 {
            state
                .send_midi(voice, MidiMessage::new(&[0x90, 36 + note, 100]).unwrap(), start)
                .unwrap();
        }
        state.midi_sampler_monitor(voice).unwrap()
    };
    let elapsed = if timed {
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(6) {
            app.update();
            std::thread::sleep(Duration::from_millis(5));
        }
        Some(started.elapsed())
    } else {
        pump_until(&mut app, "six seconds of sampler frames", || {
            monitor.read().position_frames >= u64::from(rate) * 6
        });
        None
    };
    let status = monitor.read();
    let after = AudioState::of(&app.world.resource::<Audio>()).diagnostics();
    let meter = app
        .world
        .resource::<AudioMixer>()
        .bus_meter(acacia_audio::AudioBusId::MASTER)
        .unwrap();
    AudioState::of(&app.world.resource::<Audio>()).key_off(voice).unwrap();
    let release = clock.current_samples() + u64::from(rate) / 4;
    pump_until(&mut app, "the release sample position", || {
        clock.current_samples() >= release
    });
    let released = monitor.read();
    drop(app);
    assert_eq!(status.active_notes, u32::from(notes));
    assert_eq!(status.pending_messages, 0);
    assert_eq!(status.rejected_messages, 0);
    assert_eq!(status.late_messages, 0);
    assert_eq!(status.dropped_notes, 0);
    assert_eq!(status.unmapped_notes, 0);
    assert!(meter.peak_level().is_finite() && meter.peak_level() > 1e-6);
    assert_eq!(released.active_notes, 0);
    assert_eq!(after.commands_dropped, before.commands_dropped);
    assert_eq!(after.voices_rejected, before.voices_rejected);
    assert_eq!(after.reclaim_overflow, before.reclaim_overflow);
    Measurement {
        output_format: format!("{format:?}"),
        sample_rate: rate,
        notes: u64::from(notes),
        elapsed,
        position_frames: status.position_frames,
        underrun_frames: after
            .output_underrun_frames
            .checked_sub(before.output_underrun_frames)
            .expect("underrun counter is monotonic"),
        starvations: after
            .output_starvations
            .checked_sub(before.output_starvations)
            .expect("starvation counter is monotonic"),
    }
}

const SAMPLER_LOAD_PATIENCE: std::time::Duration = std::time::Duration::from_secs(30);
