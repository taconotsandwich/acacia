use super::*;
use acacia_audio_clock::Quantization;
use acacia_audio_clock::clock::beat_clock::BeatClockInternal;
use acacia_audio_core::AudioEventId;
use acacia_audio_effects::CurveShape;
use acacia_audio_effects::CurveShapeInternal as _;
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::EventLayer;
use acacia_audio_event_model::EventTransition;
use acacia_audio_event_model::Instrument;
use acacia_audio_event_model::Marker;
use acacia_audio_event_model::SelectionMode;
use acacia_audio_event_model::TransitionDestination;
use acacia_audio_event_model::layer_crossfade::LayerCrossfade;
use acacia_audio_event_model::layer_crossfade::LayerCrossfadeInternal as _;
use acacia_audio_event_model::schema::SequenceMode;
use acacia_audio_event_model::schema::SequenceSettings;
use acacia_audio_mixer::event::AudioTransitionLatePolicy;
use acacia_audio_mixer::event::automation::Automation;
use acacia_audio_mixer::event::automation::AutomationTarget;
use acacia_audio_mixer::event::parameter::AudioEventParameterFlags;
use acacia_audio_mixer::event::parameter::AudioEventParameterInfo;
use acacia_audio_mixer::event::parameter::ParameterKind;

const A: f32 = 0.5;
const B: f32 = 0.25;
const C: f32 = 0.125;

fn range(start: f32, end: f32, fade_in: f32, fade_out: f32) -> LayerCrossfade {
    LayerCrossfade {
        parameter: "mix".into(),
        start,
        end,
        fade_in,
        fade_out,
        shape: CurveShape::Linear,
    }
}

fn plain(clip: &str) -> EventLayer {
    EventLayer {
        clip: clip.into(),
        ..Default::default()
    }
}

fn faded(clip: &str, crossfade: LayerCrossfade) -> EventLayer {
    EventLayer {
        crossfade: Some(crossfade),
        ..plain(clip)
    }
}

/// A blend of `layers` driven by a parameter named `mix`, which starts at `default`.
fn blend(default: f32, layers: Vec<EventLayer>) -> AudioEventDefinition {
    let mut event = definition(Instrument::Layered { layers });
    event.name = "blend".into();
    event.parameters = vec![AudioEventParameterInfo {
        name: "mix".into(),
        kind: ParameterKind::Continuous {
            min: 0.0,
            max: 1.0,
            default,
        },
        flags: AudioEventParameterFlags::empty(),
    }];
    event
}

/// Two tones sharing one range. The first fades out over its top half as the
/// second fades in over its bottom half.
fn pair(h: &mut Harness, frames: usize, default: f32) -> AudioEventDefinition {
    tone(h, "a", frames, A);
    tone(h, "b", frames, B);
    blend(
        default,
        vec![
            faded("a", range(0.0, 1.0, 0.0, 0.5)),
            faded("b", range(0.0, 1.0, 0.5, 0.0)),
        ],
    )
}

fn curve(target: AutomationTarget, from: f32, to: f32) -> Automation {
    Automation::new("mix", target, vec![(0.0, from), (1.0, to)]).unwrap()
}

fn volumes(h: &Harness, id: AudioEventId) -> Vec<f32> {
    let voices = &h.events.instances[&id].voices;
    voices.iter().map(|voice| voice.volume).collect()
}

fn rates(h: &Harness, id: AudioEventId) -> Vec<f32> {
    let voices = &h.events.instances[&id].voices;
    voices.iter().map(|voice| voice.playback_rate).collect()
}

#[test]
fn a_parameter_sweep_gives_the_expected_layer_gain_ratios() {
    const SWEEP: [(f32, f32, f32); 7] = [
        (0.0, 1.0, 0.0),
        (0.125, 1.0, 0.25),
        (0.25, 1.0, 0.5),
        (0.5, 1.0, 1.0),
        (0.625, 0.75, 1.0),
        (0.75, 0.5, 1.0),
        (1.0, 0.0, 1.0),
    ];
    let mut h = Harness::new(256);
    let event = pair(&mut h, 480_000, 0.0);
    let id = begin(&mut h, event);
    h.tick();
    for &(value, a, b) in SWEEP.iter().chain(SWEEP.iter().rev()) {
        h.events.set_parameter(id, "mix", value).unwrap();
        h.tick();
        assert_eq!(volumes(&h, id), [a, b], "at {value}");
        level(&h.render(64), a * A + b * B);
    }
}

#[test]
fn a_range_silences_its_layer_outside_and_fades_at_its_edges() {
    let fades = range(0.25, 0.75, 0.125, 0.25);
    for (value, gain) in [
        (0.0, 0.0),
        (0.2499, 0.0),
        (0.25, 0.0),
        (0.3125, 0.5),
        (0.375, 1.0),
        (0.5, 1.0),
        (0.625, 0.5),
        (0.75, 0.0),
        (0.7501, 0.0),
        (1.0, 0.0),
    ] {
        assert_eq!(fades.gain(value), gain, "at {value}");
    }
    let edges = range(0.25, 0.75, 0.0, 0.0);
    for (value, gain) in [(0.2499, 0.0), (0.25, 1.0), (0.75, 1.0), (0.7501, 0.0)] {
        assert_eq!(edges.gain(value), gain, "at {value}");
    }

    let mut h = Harness::new(256);
    tone(&mut h, "a", 480_000, A);
    let id = begin(&mut h, blend(0.0, vec![faded("a", fades)]));
    h.tick();
    level(&h.render(64), 0.0);
    for (value, gain) in [(0.3125, 0.5), (0.5, 1.0), (0.625, 0.5), (1.0, 0.0)] {
        h.events.set_parameter(id, "mix", value).unwrap();
        h.tick();
        level(&h.render(64), gain * A);
    }
}

#[test]
fn a_layer_starts_at_the_gain_the_parameter_asks_for() {
    let mut h = Harness::new(256);
    let event = pair(&mut h, 480_000, 0.0);
    let id = h.events.create(Arc::new(event)).unwrap();
    h.events.set_parameter(id, "mix", 0.75).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    assert_eq!(volumes(&h, id), [0.5, 1.0]);
    level(&h.render(64), 0.5 * A + B);
}

#[test]
fn a_layer_volume_target_multiplies_only_its_layer() {
    let mut h = Harness::new(256);
    tone(&mut h, "a", 480_000, A);
    tone(&mut h, "b", 480_000, B);
    let mut event = blend(
        0.0,
        vec![
            plain("a"),
            EventLayer {
                volume: 0.5,
                ..faded("b", range(0.0, 1.0, 0.5, 0.0))
            },
        ],
    );
    event.automation = vec![curve(AutomationTarget::LayerVolume { layer: 1 }, 1.0, 0.0)];
    let id = begin(&mut h, event);
    h.events.set_volume(id, 0.5).unwrap();
    h.tick();
    assert_eq!(volumes(&h, id), [0.5, 0.0]);
    level(&h.render(64), 0.5 * A);
    h.events.set_parameter(id, "mix", 0.25).unwrap();
    h.tick();
    // Event 0.5, authored 0.5, crossfade 0.5 and automation 0.75.
    assert_eq!(volumes(&h, id), [0.5, 0.5 * 0.5 * 0.5 * 0.75]);
    level(&h.render(64), 0.5 * A + 0.09375 * B);
}

#[test]
fn a_layer_rate_target_moves_only_its_layer() {
    let mut h = Harness::new(256);
    tone(&mut h, "a", 480_000, A);
    tone(&mut h, "b", 4_800, B);
    let mut event = blend(0.0, vec![plain("a"), plain("b")]);
    event.automation = vec![curve(AutomationTarget::LayerPlaybackRate { layer: 1 }, 1.0, 2.0)];
    let id = begin(&mut h, event);
    h.tick();
    assert_eq!(rates(&h, id), [1.0, 1.0]);
    level(&h.render(1_200), A + B);
    h.events.set_parameter(id, "mix", 1.0).unwrap();
    h.tick();
    assert_eq!(rates(&h, id), [1.0, 2.0]);
    // The 3,600 frames left of the second clip pass at twice the speed.
    level(&h.render(1_790), A + B);
    h.render(20);
    level(&h.render(1_000), A);
}

#[test]
fn a_layer_rate_target_applies_from_the_first_sample() {
    let mut h = Harness::new(256);
    tone(&mut h, "a", 480_000, A);
    tone(&mut h, "b", 4_800, B);
    let mut event = blend(1.0, vec![plain("a"), plain("b")]);
    event.automation = vec![curve(AutomationTarget::LayerPlaybackRate { layer: 1 }, 1.0, 2.0)];
    let id = begin(&mut h, event);
    h.tick();
    assert_eq!(rates(&h, id), [1.0, 2.0]);
    level(&h.render(2_390), A + B);
    h.render(20);
    level(&h.render(1_000), A);
}

/// The voice group holds clip layers only, so a voice's place in it is not the
/// index a target or a crossfade names.
#[test]
fn targets_name_the_instrument_layer_and_not_the_place_in_the_voice_group() {
    let mut h = Harness::new(256);
    leaf(&mut h, "x", C);
    tone(&mut h, "a", 480_000, A);
    tone(&mut h, "b", 480_000, B);
    let mut event = blend(
        0.0,
        vec![
            EventLayer {
                event: Some("x".into()),
                ..Default::default()
            },
            plain("a"),
            faded("b", range(0.0, 1.0, 1.0, 0.0)),
        ],
    );
    event.automation = vec![curve(AutomationTarget::LayerVolume { layer: 1 }, 1.0, 0.5)];
    let id = begin(&mut h, event);
    h.tick();
    let voices = &h.events.instances[&id].voices;
    assert_eq!(voices[0].layer, Some(1));
    assert_eq!(voices[1].layer, Some(2));
    assert_eq!(volumes(&h, id), [1.0, 0.0]);
    level(&h.render(64), C + A);
    h.events.set_parameter(id, "mix", 0.5).unwrap();
    h.tick();
    assert_eq!(volumes(&h, id), [0.75, 0.5]);
    level(&h.render(64), C + 0.75 * A + 0.5 * B);
}

#[test]
fn an_event_layer_takes_its_gain_and_rate_through_its_controls() {
    let mut h = Harness::new(256);
    leaf(&mut h, "x", A);
    let mut event = blend(
        0.25,
        vec![EventLayer {
            event: Some("x".into()),
            crossfade: Some(range(0.0, 1.0, 1.0, 0.0)),
            ..Default::default()
        }],
    );
    event.automation = vec![curve(AutomationTarget::LayerPlaybackRate { layer: 0 }, 1.0, 2.0)];
    let id = begin(&mut h, event);
    h.tick();
    level(&h.render(64), 0.25 * A);
    h.events.set_parameter(id, "mix", 0.5).unwrap();
    h.tick();
    let child = h.events.instances[&id].nested.children.layers[0].id;
    let inherited = &h.events.instances[&child].inherited;
    assert_eq!(inherited.volume, 0.5);
    assert_eq!(inherited.playback_rate, 1.5);
    level(&h.render(64), 0.5 * A);
}

#[test]
fn a_transition_keeps_each_voice_on_its_layer() {
    let mut h = Harness::new(256);
    let mut event = pair(&mut h, 480_000, 0.25);
    event.timeline.markers = vec![Marker {
        name: "chorus".into(),
        position_seconds: 0.75,
    }];
    event.timeline.transitions = vec![EventTransition {
        name: "jump".into(),
        instrument: None,
        bridge_seconds: None,
        destination: TransitionDestination::Marker {
            name: "chorus".into(),
            offset_seconds: 0.0,
        },
        source_region: None,
        conditions: Vec::new(),
        automatic: false,
        quantization: Quantization::NextBeat,
        fade: AudioFade::IMMEDIATE,
        late_policy: AudioTransitionLatePolicy::default(),
    }];
    let id = begin(&mut h, event);
    h.tick();
    h.render(64);
    h.tick();
    h.events.trigger_transition(id, "jump", None).unwrap();
    h.tick();
    assert_eq!(volumes(&h, id), [1.0, 0.5]);
    let voices = &h.events.instances[&id].voices;
    assert_eq!(voices[0].layer, Some(0));
    assert_eq!(voices[1].layer, Some(1));

    // Both sides of the boundary move together, so it does not show in the level.
    h.events.set_parameter(id, "mix", 0.75).unwrap();
    h.tick();
    assert_eq!(volumes(&h, id), [0.5, 1.0]);
    let old = &h.events.instances[&id].transition.as_ref().unwrap().old;
    assert_eq!(old[0].volume, 0.5);
    assert_eq!(old[1].volume, 1.0);
    let now = h.beat.clock_sample() as usize;
    level(&h.render(24_064 - now), 0.5 * A + B);
    h.tick();
    h.events.set_parameter(id, "mix", 0.25).unwrap();
    h.tick();
    assert_eq!(volumes(&h, id), [1.0, 0.5]);
    level(&h.render(64), A + 0.5 * B);
}

#[test]
fn a_blend_under_a_sequence_under_a_random_container_reads_its_own_parameter() {
    let mut h = Harness::new(256);
    let event = pair(&mut h, 4_800, 0.25);
    asset(&mut h, "blend", event);
    let mut sequence = definition(Instrument::Multi {
        clips: Vec::new(),
        selection: SelectionMode::Sequential,
        events: vec!["blend".into()],
        sequence: Some(SequenceSettings {
            mode: SequenceMode::Continuous,
            loop_count: 2,
            item_crossfade: AudioFade::IMMEDIATE,
        }),
    });
    sequence.name = "sequence".into();
    asset(&mut h, "sequence", sequence);
    let mut root = definition(Instrument::Multi {
        clips: Vec::new(),
        selection: SelectionMode::Random,
        events: vec!["sequence".into()],
        sequence: None,
    });
    root.name = "root".into();
    let id = begin(&mut h, root);
    h.tick();
    let mut sounding = 0;
    for _ in 0..200 {
        for frame in h.render(64).chunks(2) {
            if frame[0] != 0.0 {
                assert!((frame[0] - gain(A + 0.5 * B)).abs() < 1e-5, "{}", frame[0]);
                sounding += 1;
            }
        }
        h.tick();
    }
    assert_eq!(sounding, 9_600);
    assert_eq!(h.events.state(id), EventState::Stopped);
}

#[test]
fn a_moving_blend_ticks_as_cheaply_as_a_nested_parent() {
    let mut nested = Harness::new(256);
    leaf(&mut nested, "x", B);
    begin(
        &mut nested,
        definition(Instrument::Nested {
            inherit_bus: false,
            inherit_parameters: false,
            event: "x".into(),
            parameters: Default::default(),
        }),
    );
    nested.tick();
    nested.render(64);
    nested.tick();
    nested.render(64);
    let idle = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| nested.tick());

    let mut h = Harness::new(256);
    leaf(&mut h, "x", C);
    tone(&mut h, "a", 480_000, A);
    tone(&mut h, "b", 480_000, B);
    let mut event = blend(
        0.25,
        vec![
            faded("a", range(0.0, 1.0, 0.0, 0.5)),
            faded("b", range(0.0, 1.0, 0.5, 0.0)),
            EventLayer {
                event: Some("x".into()),
                crossfade: Some(range(0.0, 1.0, 1.0, 0.0)),
                ..Default::default()
            },
        ],
    );
    event.automation = vec![
        curve(AutomationTarget::LayerVolume { layer: 0 }, 1.0, 0.5),
        curve(AutomationTarget::LayerPlaybackRate { layer: 2 }, 1.0, 2.0),
    ];
    let id = begin(&mut h, event);
    h.tick();
    h.render(64);
    h.tick();
    h.render(64);
    let stable = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| h.tick());
    assert_eq!(stable.allocations, idle.allocations);
    h.render(64);
    h.events.set_parameter(id, "mix", 0.75).unwrap();
    let moved = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| h.tick());
    assert_eq!(moved.allocations, idle.allocations);
    assert_eq!(volumes(&h, id), [0.5 * 0.625, 1.0]);
}

#[test]
fn a_crossfade_shape_bends_both_fades_and_keeps_their_ends() {
    for shape in [
        CurveShape::Linear,
        CurveShape::Log,
        CurveShape::Exponential,
        CurveShape::SCurve,
        CurveShape::Constant,
    ] {
        let mut fades = range(0.25, 0.75, 0.125, 0.25);
        fades.shape = shape;
        for (value, progress) in [
            (0.25, 0.0),
            (0.28125, 0.25),
            (0.3125, 0.5),
            (0.375, 1.0),
            (0.5, 1.0),
            (0.6875, 0.25),
            (0.75, 0.0),
        ] {
            let gain = shape.sample(progress) as f32;
            assert_eq!(fades.gain(value), gain, "{shape:?} at {value}");
        }
        assert_eq!(fades.gain(0.2), 0.0, "{shape:?} below the range");
        assert_eq!(fades.gain(0.8), 0.0, "{shape:?} above the range");
    }
}

#[test]
fn a_shaped_crossfade_plays_at_the_shaped_gain() {
    let mut h = Harness::new(256);
    tone(&mut h, "a", 480_000, A);
    let mut crossfade = range(0.0, 1.0, 1.0, 0.0);
    crossfade.shape = CurveShape::SCurve;
    let id = begin(&mut h, blend(0.0, vec![faded("a", crossfade)]));
    h.tick();
    h.events.set_parameter(id, "mix", 0.25).unwrap();
    h.tick();
    assert_eq!(volumes(&h, id), [0.15625]);
    level(&h.render(64), 0.15625 * A);
}
