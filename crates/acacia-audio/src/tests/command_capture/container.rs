//! Containers run on `AudioEvents` on the main thread. A replay holds only the
//! voice commands they sent, and `Run::render` checks that applying those
//! commands and rendering them does not allocate.

use super::*;
use acacia_core::AssetId;
use acacia_loader::Handle;
use std::collections::HashMap;
use std::sync::Arc;

struct Session {
    run: Run,
    mixer: AudioMixer,
    beat: BeatClock,
    events: AudioEvents,
    clips: HashMap<String, Handle<AudioClip>>,
    definitions: HashMap<String, Handle<AudioEventDefinition>>,
}

impl Session {
    fn new() -> Self {
        let config = AudioConfig {
            buffer_size: 64,
            physical_voices: 16,
            virtual_voices: 16,
            ..Default::default()
        };
        let run = Run::configured(config.clone());
        let mixer = AudioMixer::new(&run.audio, &config).unwrap();
        let beat = BeatClock::new(run.mixer.clock_handle());
        let events = AudioEvents::new(&run.audio, 32, 7).unwrap();
        Self {
            run,
            mixer,
            beat,
            events,
            clips: HashMap::new(),
            definitions: HashMap::new(),
        }
    }

    fn leaf(&mut self, path: &str, amplitude: f32) {
        let clip = Handle::new(AssetId::new());
        clip.set_loading();
        clip.set_loaded(AudioClip::buffered(
            vec![amplitude; 48_000].into(),
            48_000,
            1,
            48_000,
            1.0,
        ));
        self.clips.insert(path.into(), clip);
        self.asset(path, event(Instrument::Single { clip: path.into() }));
    }

    fn asset(&mut self, path: &str, definition: AudioEventDefinition) {
        let handle = Handle::new(AssetId::new());
        handle.set_loading();
        handle.set_loaded(definition);
        self.definitions.insert(path.into(), handle);
    }

    fn tick(&mut self) {
        let Self {
            run,
            mixer,
            beat,
            events,
            clips,
            definitions,
        } = self;
        events.update(
            &mut run.audio,
            mixer,
            beat,
            |path| {
                clips
                    .get(path)
                    .cloned()
                    .ok_or_else(|| AudioError::InvalidEvent(path.into()))
            },
            |path| {
                definitions
                    .get(path)
                    .cloned()
                    .ok_or_else(|| AudioError::InvalidEvent(path.into()))
            },
            |path| Err(AudioError::InvalidEvent(path.into())),
        );
    }
}

fn event(instrument: Instrument) -> AudioEventDefinition {
    AudioEventDefinition {
        listeners: None,
        time_stretch: Default::default(),
        concurrency: Vec::new(),
        effects: Vec::new(),
        sends: Vec::new(),
        modulators: Vec::new(),
        spatializer: None,
        name: "container".into(),
        bus: "Master".into(),
        priority: 128,
        max_instances: 4,
        stealing: StealingMode::Oldest,
        instrument,
        parameters: Vec::new(),
        automation: Vec::new(),
        timeline: Default::default(),
        fade_in: Fade::NONE,
        fade_out: Fade::NONE,
    }
}

#[test]
fn replay_of_a_switch_reselect_matches_the_live_render() {
    let mut session = Session::new();
    session.leaf("grass", 0.5);
    session.leaf("stone", 0.25);
    let mut definition = event(Instrument::Switch(SwitchContainer {
        parameter: "surface".into(),
        cases: vec![
            SwitchCase {
                label: "grass".into(),
                event: "grass".into(),
            },
            SwitchCase {
                label: "stone".into(),
                event: "stone".into(),
            },
        ],
        default_event: None,
        crossfade: Fade::linear(0.05),
        child: Default::default(),
    }));
    definition.parameters = vec![ParameterDefinition {
        name: "surface".into(),
        kind: ParameterKind::Labeled {
            labels: vec!["grass".into(), "stone".into()],
            default: 0,
        },
        flags: ParameterFlags::empty(),
    }];
    let capture = session
        .run
        .audio
        .capture_commands(Default::default())
        .unwrap();
    let root = session.events.create(Arc::new(definition)).unwrap();
    session.events.start(root, Quantization::Immediate).unwrap();
    session.tick();
    session.run.render(128);
    session
        .events
        .set_parameter_label(root, "surface", "stone")
        .unwrap();
    for _ in 0..50 {
        session.tick();
        session.run.render(64);
    }
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    let expected = std::mem::take(&mut session.run.samples);
    let settled = 0.25 * std::f32::consts::FRAC_1_SQRT_2;
    assert!((expected[expected.len() - 2] - settled).abs() < 1e-5);
    assert_eq!(replay(log.clone(), &[1, 17, 200]), expected);
    assert_eq!(replay(log, &[1024]), expected);
}

#[test]
fn replay_of_a_nested_blend_matches_the_live_render() {
    let mut session = Session::new();
    session.leaf("low", 0.25);
    session.leaf("high", 0.125);
    session.asset(
        "blend",
        event(Instrument::Layered {
            layers: vec![
                EventLayer {
                    event: Some("low".into()),
                    ..Default::default()
                },
                EventLayer {
                    clip: "high".into(),
                    ..Default::default()
                },
            ],
        }),
    );
    let capture = session
        .run
        .audio
        .capture_commands(Default::default())
        .unwrap();
    let root = session
        .events
        .create(Arc::new(event(Instrument::Multi {
            clips: Vec::new(),
            selection: SelectionMode::Random,
            events: vec!["blend".into()],
            sequence: None,
        })))
        .unwrap();
    session.events.start(root, Quantization::Immediate).unwrap();
    for _ in 0..8 {
        session.tick();
        session.run.render(64);
    }
    session.events.stop(root, Fade::linear(0.01)).unwrap();
    for _ in 0..16 {
        session.tick();
        session.run.render(64);
    }
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    let expected = std::mem::take(&mut session.run.samples);
    let blend = 0.375 * std::f32::consts::FRAC_1_SQRT_2;
    assert!((expected[0] - blend).abs() < 1e-5);
    assert_eq!(expected[expected.len() - 2], 0.0);
    assert_eq!(replay(log.clone(), &[1, 17, 200]), expected);
    assert_eq!(replay(log, &[1024]), expected);
}
