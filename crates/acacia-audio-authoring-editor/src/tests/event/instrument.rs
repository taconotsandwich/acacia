use acacia_audio::engine::RawId as _;
use acacia_audio::engine::Validate;
use std::sync::Arc;

use acacia_audio::{
    AudioBusId, AudioEffectParameterValue, AudioEffectPreset, AudioEvents, AudioFade, AudioSendTap, CurveShape,
    EffectDefinition, EventLayer, EventState, Instrument, LayerCrossfade, Quantization, SelectionMode, VoiceSend,
};

use super::super::fields::{effect_row, fade_text, layer_row, parse_fade, send_row};
use super::super::instrument_edit::*;
use super::{EVENT, Runtime, SEED, Stage, authored, parse};

const THREE: &str = "one\ntwo\nthree";

/// The event as a multi instrument, chosen by the button `selection`, authored
/// through the panel's edits and read back from its document.
fn multi(selection: &str) -> Arc<acacia_audio::AudioEventDefinition> {
    let text = authored(EVENT, |event| {
        apply_click(event, KIND_MULTI).unwrap();
        apply_text(event, CLIPS, THREE).unwrap();
        apply_click(event, selection).unwrap();
    });
    let event = parse(&text);
    event.validate().unwrap();
    Arc::new(event)
}

/// Which clip each of `starts` instances played, from one seed.
fn picks(event: &Arc<acacia_audio::AudioEventDefinition>, seed: u64, starts: usize) -> Vec<usize> {
    let mut runtime = Runtime::new(seed);
    runtime.clip("one", 4);
    runtime.clip("two", 8);
    runtime.clip("three", 16);
    (0..starts)
        .map(|_| {
            runtime.start(event);
            runtime.tick();
            let played = runtime.played();
            assert_eq!(played.len(), 1, "one start plays one clip");
            match played[0] {
                4 => 0,
                8 => 1,
                16 => 2,
                other => panic!("no clip is {other} frames long"),
            }
        })
        .collect()
}

#[test]
fn sequential_selection_walks_the_authored_clips_in_order() {
    let event = multi(SELECT_SEQUENTIAL);
    assert_eq!(picks(&event, SEED, 7), [0, 1, 2, 0, 1, 2, 0]);
}

#[test]
fn random_selection_follows_the_seed() {
    let event = multi(SELECT_RANDOM);
    let first = picks(&event, SEED, 12);
    assert_eq!(first, picks(&event, SEED, 12));
    assert_ne!(first, picks(&event, SEED + 1, 12));
}

#[test]
fn shuffle_selection_plays_every_clip_each_cycle() {
    let event = multi(SELECT_SHUFFLE);
    let order = picks(&event, SEED, 12);
    assert_eq!(order, picks(&event, SEED, 12));
    for cycle in order.chunks(3) {
        let mut sorted = cycle.to_vec();
        sorted.sort_unstable();
        assert_eq!(sorted, [0, 1, 2], "{order:?}");
    }
}

#[test]
fn no_repeat_selection_never_plays_a_clip_twice_running() {
    let event = multi(SELECT_NO_REPEAT);
    let order = picks(&event, SEED, 24);
    assert_eq!(order, picks(&event, SEED, 24));
    assert!(order.windows(2).all(|pair| pair[0] != pair[1]), "{order:?}");
}

/// Which clip started on which tick, with the clock moving between ticks.
fn scatter(event: &Arc<acacia_audio::AudioEventDefinition>, seed: u64) -> Vec<(usize, usize)> {
    let mut runtime = Runtime::new(seed);
    runtime.clip("one", 4);
    runtime.clip("two", 8);
    runtime.start(event);
    let clock = runtime.audio.clock_handle();
    let mut spawns = Vec::new();
    for tick in 0..200 {
        runtime.tick();
        spawns.extend(runtime.played().into_iter().map(|frames| (tick, frames)));
        clock.advance(2_400);
    }
    spawns
}

#[test]
fn a_scatterer_schedules_its_authored_count_from_the_seed() {
    let text = authored(EVENT, |event| {
        apply_click(event, KIND_SCATTERER).unwrap();
        apply_text(event, CLIPS, "one\ntwo").unwrap();
        apply_text(event, SCATTER_MIN, "0.1").unwrap();
        apply_text(event, SCATTER_MAX, "0.4").unwrap();
        apply_text(event, SCATTER_SPREAD, "2").unwrap();
        apply_text(event, SCATTER_COUNT, "8").unwrap();
    });
    let event = parse(&text);
    event.validate().unwrap();
    assert!(matches!(
        event.instrument,
        Instrument::Scatterer {
            interval_seconds: (min, max),
            spread,
            count: 8,
            ..
        } if min == 0.1 && max == 0.4 && spread == 2.0
    ));

    let event = Arc::new(event);
    let spawns = scatter(&event, SEED);
    assert_eq!(spawns.len(), 8, "{spawns:?}");
    assert_eq!(spawns, scatter(&event, SEED));
    assert_ne!(spawns, scatter(&event, SEED + 1));
}

#[test]
fn a_layered_instrument_starts_every_layer_with_its_settings() {
    let text = authored(EVENT, |event| {
        apply_click(event, KIND_LAYERED).unwrap();
        apply_text(event, LAYERS, "one, volume=0.5\ntwo, rate=1.25").unwrap();
        apply_text(event, FADE_IN, "0.25 s_curve").unwrap();
        apply_text(event, SENDS, "3=0.5, pre").unwrap();
    });
    let event = parse(&text);
    event.validate().unwrap();
    assert_eq!(
        event.fade_in,
        AudioFade {
            seconds: 0.25,
            shape: CurveShape::SCurve
        }
    );

    let mut runtime = Runtime::new(SEED);
    runtime.clip("one", 4);
    runtime.clip("two", 8);
    runtime.start(&Arc::new(event));
    runtime.tick();
    // Layers start as one group, on the first tick, so the voices say it.
    let mut voices: Vec<(f32, f32)> = runtime
        .voices()
        .iter()
        .map(|voice| (voice.volume, voice.playback_rate))
        .collect();
    voices.sort_by(|left, right| left.0.total_cmp(&right.0));
    assert_eq!(voices, [(0.5, 1.0), (1.0, 1.25)]);
    let sends = VoiceSend {
        bus: AudioBusId::from_raw(3),
        level: 0.5,
        tap: AudioSendTap::PreFader,
    };
    assert!(runtime.voices().iter().all(|voice| voice.sends == [sends]));
}

#[test]
fn dependencies_follow_the_authored_references_and_mark_the_missing() {
    let mut event = parse(EVENT);
    assert_eq!(dependency_rows(&event, |_| true), "one");

    apply_click(&mut event, KIND_LAYERED).unwrap();
    apply_text(&mut event, LAYERS, "one\nevent other\none").unwrap();
    assert_eq!(dependency_rows(&event, |_| true), "one\nother");
    assert_eq!(
        dependency_rows(&event, |reference| reference != "other"),
        "one\nother (missing)"
    );

    apply_click(&mut event, KIND_MULTI).unwrap();
    apply_text(&mut event, CLIPS, THREE).unwrap();
    assert_eq!(
        dependency_rows(&parse(&authored(EVENT, |stored| *stored = event)), |_| true),
        "one\ntwo\nthree"
    );
}

#[test]
fn a_clip_that_does_not_resolve_fails_its_instance_by_name() {
    let text = authored(EVENT, |event| {
        apply_text(event, CLIPS, "nowhere").unwrap();
    });
    let mut runtime = Runtime::new(SEED);
    let id = runtime.start(&Arc::new(parse(&text)));
    runtime.tick();
    runtime.tick();
    assert_eq!(runtime.events.state(id), EventState::Stopped);
    let instance = runtime.events.instance(id).unwrap();
    assert!(instance.error().unwrap().contains("nowhere"));
}

#[test]
fn stopping_an_instance_ends_its_voice_in_the_engine() {
    let mut stage = Stage::new();
    let clip = stage.clip("tone", 480_000);
    let text = authored(EVENT, |event| {
        apply_text(event, CLIPS, &clip).unwrap();
    });
    let event = Arc::new(parse(&text));
    let id = {
        let mut events = stage.app.world.resource_mut::<AudioEvents>();
        let id = events.create(event).unwrap();
        events.start(id, Quantization::Immediate).unwrap();
        id
    };
    stage.pump(480);
    stage.pump(480);
    assert_eq!(stage.voices(), 1);
    assert_eq!(stage.app.world.resource::<AudioEvents>().state(id), EventState::Playing);

    stage
        .app
        .world
        .resource_mut::<AudioEvents>()
        .stop(id, AudioFade::IMMEDIATE)
        .unwrap();
    for _ in 0..8 {
        stage.pump(480);
    }
    assert_eq!(stage.app.world.resource::<AudioEvents>().state(id), EventState::Stopped);
    assert_eq!(stage.voices(), 0);
}

#[test]
fn each_kind_persists_through_the_document_and_validates() {
    let mut text = EVENT.to_owned();
    let authorings: [(&str, &[(&str, &str)]); 4] = [
        (KIND_MULTI, &[(CLIPS, THREE)]),
        (KIND_SCATTERER, &[(SCATTER_MIN, "0.5"), (SCATTER_COUNT, "3")]),
        (KIND_LAYERED, &[(LAYERS, "one\ntwo, volume=0.25")]),
        (KIND_SINGLE, &[(CLIPS, "two")]),
    ];
    for (kind, fields) in authorings {
        let mut draft = parse(&text);
        apply_click(&mut draft, kind).unwrap();
        for (id, value) in fields {
            apply_text(&mut draft, id, value).unwrap();
        }
        apply_text(&mut draft, FADE_OUT, "0.5 ease_out").unwrap();
        let expected = draft.clone();
        text = authored(&text, |event| *event = draft);
        let stored = parse(&text);
        assert_eq!(
            toml::Table::try_from(&stored).unwrap(),
            toml::Table::try_from(&expected).unwrap()
        );
        stored.validate().unwrap();
        assert!(text.starts_with("# Authored by hand.\n"), "{text}");
    }
    assert!(matches!(parse(&text).instrument, Instrument::Single { clip } if clip == "two"));
}

#[test]
fn a_change_of_kind_carries_the_clips_and_the_same_kind_changes_nothing() {
    let mut event = parse(EVENT);
    apply_click(&mut event, KIND_MULTI).unwrap();
    apply_text(&mut event, CLIPS, THREE).unwrap();
    apply_click(&mut event, SELECT_SEQUENTIAL).unwrap();
    let selected = event.instrument.clone();
    apply_click(&mut event, KIND_MULTI).unwrap();
    assert_eq!(
        toml::Value::try_from(&event.instrument).unwrap(),
        toml::Value::try_from(&selected).unwrap()
    );

    apply_click(&mut event, KIND_LAYERED).unwrap();
    let Instrument::Layered { layers } = &event.instrument else {
        panic!("a layered instrument");
    };
    let clips: Vec<&str> = layers.iter().map(|layer| layer.clip.as_str()).collect();
    assert_eq!(clips, ["one", "two", "three"]);

    apply_click(&mut event, KIND_SINGLE).unwrap();
    assert!(matches!(&event.instrument, Instrument::Single { clip } if clip == "one"));
}

#[test]
fn a_field_that_does_not_read_leaves_the_event_as_it_was() {
    let mut event = parse(EVENT);
    apply_click(&mut event, KIND_SCATTERER).unwrap();
    let before = toml::Table::try_from(&event).unwrap();
    for (id, text) in [
        (SCATTER_MIN, "soon"),
        (SCATTER_MAX, "NaN"),
        (SCATTER_COUNT, "-1"),
        (FADE_IN, "-1"),
        (FADE_IN, "1 sideways"),
        (FADE_OUT, "1 linear more"),
        (SENDS, "3"),
        (SENDS, "three=1"),
        (SENDS, "3=1, sideways"),
        (LAYERS, "one"),
        (EFFECTS, "LowPass"),
    ] {
        assert!(apply_text(&mut event, id, text).is_err(), "{id}: {text}");
        assert_eq!(toml::Table::try_from(&event).unwrap(), before, "{id}");
    }

    apply_click(&mut event, KIND_LAYERED).unwrap();
    assert!(apply_text(&mut event, LAYERS, "one, volume=loud").is_err());
    assert!(apply_text(&mut event, LAYERS, "one, width=2").is_err());
    assert!(apply_text(&mut event, CLIPS, "one").is_err());
    assert!(apply_click(&mut event, SELECT_RANDOM).is_err());

    apply_click(&mut event, KIND_SINGLE).unwrap();
    assert!(apply_text(&mut event, CLIPS, "one\ntwo").is_err());
}

#[test]
fn rows_show_what_they_read() {
    let fade = parse_fade("fade", "0.5 ease_in").unwrap();
    assert_eq!(fade_text(fade), "0.5 ease_in");
    assert_eq!(parse_fade("fade", "").unwrap(), AudioFade::IMMEDIATE);
    assert_eq!(fade_text(parse_fade("fade", "2").unwrap()), "2 linear");

    let mut event = parse(EVENT);
    apply_text(&mut event, SENDS, "3=0.5, pre\n4=1").unwrap();
    let sends: Vec<String> = event.sends.iter().map(send_row).collect();
    assert_eq!(sends, ["3=0.5, pre", "4=1"]);

    apply_click(&mut event, KIND_LAYERED).unwrap();
    let rows = "one, volume=0.5, rate=2\nevent other";
    apply_text(&mut event, LAYERS, rows).unwrap();
    let Instrument::Layered { layers } = &event.instrument else {
        panic!("a layered instrument");
    };
    let shown: Vec<String> = layers.iter().map(layer_row).collect();
    assert_eq!(shown.join("\n"), rows);
}

fn faded(clip: &str, start: f32) -> EventLayer {
    EventLayer {
        clip: clip.to_owned(),
        crossfade: Some(LayerCrossfade {
            parameter: "mix".to_owned(),
            start,
            end: start + 1.0,
            fade_in: 0.0,
            fade_out: 0.0,
            shape: Default::default(),
        }),
        ..EventLayer::default()
    }
}

#[test]
fn layer_rows_keep_the_crossfades_they_do_not_show() {
    let start_of = |layer: &EventLayer| layer.crossfade.as_ref().map(|fade| fade.start);
    let mut event = parse(EVENT);
    event.instrument = Instrument::Layered {
        layers: vec![faded("one", 0.0), faded("two", 1.0), faded("three", 2.0)],
    };

    // Removing a row leaves each other layer its own crossfade.
    apply_text(&mut event, LAYERS, "two\nthree").unwrap();
    let Instrument::Layered { layers } = &event.instrument else {
        panic!("a layered instrument");
    };
    assert_eq!(start_of(&layers[0]), Some(1.0));
    assert_eq!(start_of(&layers[1]), Some(2.0));

    // A row that changed its clip keeps the crossfade at its place.
    apply_text(&mut event, LAYERS, "renamed\nthree").unwrap();
    let Instrument::Layered { layers } = &event.instrument else {
        panic!("a layered instrument");
    };
    assert_eq!(start_of(&layers[0]), Some(1.0));
    assert_eq!(start_of(&layers[1]), Some(2.0));
}

#[test]
fn clip_rows_leave_the_nested_entries_of_a_multi_alone() {
    let mut event = parse(EVENT);
    event.instrument = Instrument::Multi {
        clips: vec!["one".to_owned()],
        selection: SelectionMode::Sequential,
        events: vec!["other".to_owned()],
        sequence: Some(Default::default()),
    };
    apply_text(&mut event, CLIPS, "two").unwrap();
    let Instrument::Multi {
        clips,
        events,
        sequence,
        ..
    } = &event.instrument
    else {
        panic!("a multi instrument");
    };
    assert_eq!(clips, &["two"]);
    assert_eq!(events, &["other"]);
    assert!(sequence.is_some());

    // A sequence only holds under sequential selection.
    apply_click(&mut event, SELECT_SHUFFLE).unwrap();
    assert!(matches!(&event.instrument, Instrument::Multi { sequence: None, .. }));
}

fn gain() -> AudioEffectPreset {
    AudioEffectPreset {
        effect: EffectDefinition::Registered {
            processor: "gain".to_owned(),
        },
        parameters: vec![
            (0, AudioEffectParameterValue::Float(0.5)),
            (1, AudioEffectParameterValue::Integer(4)),
            (2, AudioEffectParameterValue::Float(1.0)),
        ],
        bypass: false,
    }
}

#[test]
fn effect_rows_edit_existing_presets_in_place() {
    let mut event = parse(EVENT);
    event.effects = vec![gain()];
    assert_eq!(effect_row(&event.effects[0]), "Custom, 0=0.5, 2=1");

    apply_text(&mut event, EFFECTS, "Custom, bypass, 0=0.25, 5=2").unwrap();
    assert!(event.effects[0].bypass);
    assert_eq!(
        event.effects[0].parameters,
        [
            (0, AudioEffectParameterValue::Float(0.25)),
            (1, AudioEffectParameterValue::Integer(4)),
            (5, AudioEffectParameterValue::Float(2.0)),
        ]
    );

    let before = event.effects.clone();
    for row in ["", "Custom\nCustom", "LowPass", "Custom, 0"] {
        assert!(apply_text(&mut event, EFFECTS, row).is_err(), "{row}");
        assert_eq!(event.effects, before);
    }
}
