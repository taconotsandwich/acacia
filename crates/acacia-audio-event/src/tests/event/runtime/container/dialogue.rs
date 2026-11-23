//! Dialogue through the engine: which line a start picks, and what it plays.

use super::*;
use acacia_audio_device::AudioEventDefinition;
use acacia_audio_device::Instrument;
use acacia_audio_device::dialogue::DialogueEventInternal as _;
use acacia_audio_device::event::selection::Random;
use acacia_audio_device::{
    event::dialogue::DIALOGUE_WILDCARD as WILD, event::dialogue::DialogueEntry,
    event::dialogue::DialogueEvent,
};
use acacia_audio_mixer::clock::Quantization;
use acacia_audio_mixer::config::AudioConfig;
use acacia_audio_mixer::config::BusConfig;
use acacia_audio_mixer::event::AudioEventId;
use acacia_audio_mixer::event::parameter::ParameterDefinition;
use acacia_audio_mixer::event::parameter::ParameterFlags;
use acacia_audio_mixer::event::parameter::ParameterKind;

#[path = "dialogue/banks.rs"]
mod banks;

const SEED: u64 = 0x5eed_1234_abcd;

/// Every line by name, each at a level that tells it apart in rendered PCM.
const LINES: [(&str, f32); 5] = [
    ("hero_calm", 0.5),
    ("hero_any", 0.375),
    ("any_calm", 0.25),
    ("any_any", 0.125),
    ("fallback", 0.0625),
];

fn amplitude_of(line: &str) -> f32 {
    LINES.iter().find(|(name, _)| *name == line).unwrap().1
}

fn labeled(name: &str, labels: &[&str]) -> ParameterDefinition {
    ParameterDefinition {
        name: name.into(),
        kind: ParameterKind::Labeled {
            labels: labels.iter().map(|label| (*label).into()).collect(),
            default: 0,
        },
        flags: ParameterFlags::empty(),
    }
}

fn entry(speaker: &str, mood: &str, event: &str) -> DialogueEntry {
    DialogueEntry {
        path: vec![speaker.into(), mood.into()],
        event: event.into(),
        weight: 1.0,
    }
}

fn weighted(event: &str, weight: f32) -> DialogueEntry {
    DialogueEntry {
        weight,
        ..entry("hero", "calm", event)
    }
}

fn lines(entries: Vec<DialogueEntry>, fallback: Option<&str>) -> DialogueEvent {
    DialogueEvent {
        arguments: vec!["speaker".into(), "mood".into()],
        entries,
        fallback: fallback.map(Into::into),
        child: Default::default(),
    }
}

fn speaking(dialogue: DialogueEvent) -> AudioEventDefinition {
    let mut event = definition(Instrument::Dialogue(dialogue));
    event.name = "dialogue".into();
    event.parameters = vec![
        labeled("speaker", &["hero", "villain"]),
        labeled("mood", &["calm", "angry"]),
    ];
    event
}

fn harness() -> Harness {
    let mut h = Harness::new(256);
    for (line, amplitude) in LINES {
        leaf(&mut h, line, amplitude);
    }
    h
}

fn seeded(seed: u64) -> Harness {
    let mut h = harness();
    h.events = AudioEvents::new(&h.audio, 512, seed).unwrap();
    h
}

/// Start `root` with these labels and let it pick.
fn say(h: &mut Harness, root: AudioEventId, speaker: &str, mood: &str) {
    h.events
        .set_parameter_label(root, "speaker", speaker)
        .unwrap();
    h.events.set_parameter_label(root, "mood", mood).unwrap();
    h.events.start(root, Quantization::Immediate).unwrap();
    h.tick();
}

fn speak(h: &mut Harness, dialogue: DialogueEvent, speaker: &str, mood: &str) -> AudioEventId {
    let root = h.events.create(Arc::new(speaking(dialogue))).unwrap();
    say(h, root, speaker, mood);
    root
}

fn line_of(h: &Harness, root: AudioEventId) -> String {
    let child = h.events.child(root).unwrap().expect("a line playing");
    h.events.instance(child).unwrap().asset_reference().into()
}

fn wait_for_stop(h: &mut Harness, root: AudioEventId) {
    for _ in 0..4 {
        h.tick();
        h.render(64);
    }
    assert_eq!(h.events.state(root), EventState::Stopped);
}

fn draws_taken(h: &mut Harness, seed: u64, draws: usize) {
    let mut twin = Random::new(seed);
    for _ in 0..draws {
        twin.unit();
    }
    assert_eq!(h.events.random.unit(), twin.unit());
}

fn loading(h: &mut Harness, path: &str) -> Handle<AudioEventDefinition> {
    let handle = Handle::new(AssetId::new());
    handle.set_loading();
    h.definitions.insert(path.into(), handle.clone());
    handle
}

#[test]
fn the_most_specific_entry_plays_whatever_the_list_order() {
    let tree = || {
        vec![
            entry(WILD, WILD, "any_any"),
            entry("hero", WILD, "hero_any"),
            entry(WILD, "calm", "any_calm"),
            entry("hero", "calm", "hero_calm"),
        ]
    };
    let cases = [
        ("hero", "calm", "hero_calm"),
        ("hero", "angry", "hero_any"),
        ("villain", "calm", "any_calm"),
        ("villain", "angry", "any_any"),
    ];
    for reversed in [false, true] {
        for (speaker, mood, expected) in cases {
            let mut entries = tree();
            if reversed {
                entries.reverse();
            }
            let mut h = harness();
            let root = speak(&mut h, lines(entries, Some("fallback")), speaker, mood);
            assert_eq!(line_of(&h, root), expected);
            level(&h.render(64), amplitude_of(expected));
        }
    }
}

/// The best of `paths` for the arguments a, b, c labeled x, y, z.
fn best(paths: &[[&str; 3]]) -> Option<Vec<String>> {
    let dialogue = DialogueEvent {
        arguments: vec!["a".into(), "b".into(), "c".into()],
        entries: paths
            .iter()
            .map(|path| DialogueEntry {
                path: path.iter().map(|label| (*label).into()).collect(),
                event: "line".into(),
                weight: 1.0,
            })
            .collect(),
        fallback: None,
        child: Default::default(),
    };
    dialogue
        .best_path(|argument| match argument {
            "a" => Some("x"),
            "b" => Some("y"),
            "c" => Some("z"),
            _ => None,
        })
        .map(<[String]>::to_vec)
}

#[test]
fn wildcards_order_by_how_many_and_then_by_the_earlier_argument() {
    let cases: [(&[[&str; 3]], [&str; 3]); 5] = [
        // More exact labels beat an exact label at an earlier argument.
        (&[["x", WILD, WILD], [WILD, "y", "z"]], [WILD, "y", "z"]),
        // Equally many: the earlier argument decides.
        (&[[WILD, "y", WILD], ["x", WILD, WILD]], ["x", WILD, WILD]),
        (&[[WILD, WILD, "z"], [WILD, "y", WILD]], [WILD, "y", WILD]),
        (&[["x", WILD, "z"], ["x", "y", WILD]], ["x", "y", WILD]),
        // A label that differs is no match, however exact the rest.
        (&[["w", "y", "z"], [WILD, WILD, WILD]], [WILD, WILD, WILD]),
    ];
    for (paths, expected) in cases {
        let expected = Some(expected.map(String::from).to_vec());
        assert_eq!(best(paths), expected);
        let reversed: Vec<_> = paths.iter().rev().copied().collect();
        assert_eq!(best(&reversed), expected);
    }
    assert_eq!(best(&[["w", WILD, WILD], [WILD, "w", WILD]]), None);
}

/// The line each of `starts` starts of one event plays.
fn picks(seed: u64, starts: usize) -> Vec<String> {
    let mut h = seeded(seed);
    let dialogue = lines(
        vec![
            weighted("hero_calm", 3.0),
            weighted("hero_any", 1.0),
            entry(WILD, WILD, "any_any"),
        ],
        None,
    );
    let root = h.events.create(Arc::new(speaking(dialogue))).unwrap();
    (0..starts)
        .map(|_| {
            say(&mut h, root, "hero", "calm");
            let line = line_of(&h, root);
            h.events.stop(root, Fade::NONE).unwrap();
            wait_for_stop(&mut h, root);
            line
        })
        .collect()
}

#[test]
fn weights_choose_among_equal_matches_and_the_seed_fixes_the_order() {
    let first = picks(SEED, 400);
    assert_eq!(first, picks(SEED, 400));
    assert_ne!(first, picks(SEED + 0x1357_9bdf, 400));
    let heavy = first.iter().filter(|line| *line == "hero_calm").count();
    let light = first.iter().filter(|line| *line == "hero_any").count();
    assert_eq!(heavy + light, 400, "only the most specific entries play");
    assert!((260..=340).contains(&heavy), "{heavy} of 400 at weight 3:1");
}

#[test]
fn a_lone_match_and_the_fallback_take_no_draw() {
    let mut h = seeded(SEED);
    let root = speak(
        &mut h,
        lines(vec![entry("hero", WILD, "hero_any")], Some("fallback")),
        "hero",
        "angry",
    );
    assert_eq!(line_of(&h, root), "hero_any");
    let other = speak(
        &mut h,
        lines(vec![entry("hero", WILD, "hero_any")], Some("fallback")),
        "villain",
        "angry",
    );
    assert_eq!(line_of(&h, other), "fallback");
    draws_taken(&mut h, SEED, 0);
}

#[test]
fn the_fallback_plays_when_nothing_matches_under_every_seed() {
    for seed in [SEED, SEED + 1, SEED + 2] {
        let mut h = seeded(seed);
        let root = speak(
            &mut h,
            lines(
                vec![weighted("hero_calm", 1.0), weighted("hero_any", 1.0)],
                Some("fallback"),
            ),
            "villain",
            "calm",
        );
        assert_eq!(line_of(&h, root), "fallback");
        assert_eq!(h.events.instance(root).unwrap().error(), None);
        level(&h.render(64), amplitude_of("fallback"));
    }
}

#[test]
fn no_match_and_no_fallback_fails_only_its_own_instance() {
    let mut h = harness();
    let bystander = speak(
        &mut h,
        lines(vec![entry(WILD, WILD, "hero_calm")], None),
        "hero",
        "calm",
    );
    level(&h.render(64), amplitude_of("hero_calm"));
    let root = speak(
        &mut h,
        lines(vec![entry("hero", WILD, "hero_any")], None),
        "villain",
        "calm",
    );
    assert_eq!(h.events.child(root).unwrap(), None);
    let reported = |h: &Harness| {
        h.events
            .inspect_events()
            .instances
            .into_iter()
            .find(|instance| instance.id == root)
            .unwrap()
            .error
    };
    let error = reported(&h).expect("a reported failure");
    assert!(error.contains("no entry matches"), "{error}");
    wait_for_stop(&mut h, root);
    assert!(reported(&h).is_some(), "the report outlasts the stop");
    assert_eq!(h.events.state(bystander), EventState::Playing);
    level(&h.render(64), amplitude_of("hero_calm"));

    // A later start with labels that match plays, and clears the report.
    say(&mut h, root, "hero", "calm");
    assert_eq!(line_of(&h, root), "hero_any");
    assert_eq!(reported(&h), None);
}

#[test]
fn a_label_set_after_the_start_waits_for_the_next_start() {
    let mut h = harness();
    let dialogue = lines(
        vec![
            entry("hero", "calm", "hero_calm"),
            entry("villain", "calm", "any_calm"),
        ],
        None,
    );
    let root = speak(&mut h, dialogue, "hero", "calm");
    let child = h.events.child(root).unwrap().unwrap();
    h.events
        .set_parameter_label(root, "speaker", "villain")
        .unwrap();
    for _ in 0..3 {
        h.tick();
        assert_eq!(h.events.child(root).unwrap(), Some(child));
        level(&h.render(64), amplitude_of("hero_calm"));
    }
    h.events.stop(root, Fade::NONE).unwrap();
    wait_for_stop(&mut h, root);

    say(&mut h, root, "villain", "calm");
    assert_eq!(line_of(&h, root), "any_calm");
    level(&h.render(64), amplitude_of("any_calm"));
}

#[test]
fn a_loading_line_holds_the_pick_and_draws_once() {
    let mut h = seeded(SEED);
    let handles = [loading(&mut h, "slow"), loading(&mut h, "slower")];
    let root = speak(
        &mut h,
        lines(vec![weighted("slow", 1.0), weighted("slower", 1.0)], None),
        "hero",
        "calm",
    );
    let wanted = |h: &Harness| {
        h.events
            .instances
            .get(&root)
            .unwrap()
            .nested
            .selection
            .wanted
            .unwrap()
    };
    let picked = wanted(&h);
    for _ in 0..8 {
        h.tick();
        assert_eq!(wanted(&h), picked);
        assert_eq!(h.events.child(root).unwrap(), None);
        assert_eq!(h.events.instance(root).unwrap().error(), None);
    }
    draws_taken(&mut h, SEED, 1);

    let mut line = definition(Instrument::Single {
        clip: "hero_calm".into(),
    });
    line.name = "line".into();
    handles[picked].set_loaded(line);
    h.tick();
    assert_eq!(line_of(&h, root), ["slow", "slower"][picked]);
    level(&h.render(64), amplitude_of("hero_calm"));
}

#[test]
fn a_line_that_cannot_load_stops_only_its_own_dialogue() {
    let mut h = harness();
    let bystander = speak(
        &mut h,
        lines(vec![entry(WILD, WILD, "hero_calm")], None),
        "hero",
        "calm",
    );
    let handle = loading(&mut h, "gone");
    let root = speak(
        &mut h,
        lines(vec![entry(WILD, WILD, "gone")], Some("fallback")),
        "hero",
        "calm",
    );
    assert_eq!(h.events.instance(root).unwrap().error(), None);
    handle.set_missing();
    h.tick();
    let error = h.events.instance(root).unwrap().error().unwrap();
    assert!(error.contains("missing"), "{error}");
    wait_for_stop(&mut h, root);
    assert_eq!(h.events.state(bystander), EventState::Playing);
    level(&h.render(64), amplitude_of("hero_calm"));
}

#[test]
fn a_paused_start_picks_when_it_resumes() {
    let mut h = seeded(SEED);
    let root = h
        .events
        .create(Arc::new(speaking(lines(
            vec![weighted("hero_calm", 1.0), weighted("hero_any", 1.0)],
            None,
        ))))
        .unwrap();
    h.events.start(root, Quantization::Immediate).unwrap();
    h.events.pause(root).unwrap();
    h.tick();
    assert_eq!(h.events.child(root).unwrap(), None);
    draws_taken(&mut h, SEED, 0);
    h.events.resume(root).unwrap();
    h.tick();
    assert!(h.events.child(root).unwrap().is_some());
}

#[test]
fn the_event_ends_with_its_line_and_the_next_start_picks_again() {
    let mut h = harness();
    tone(&mut h, "short", 480, 0.5);
    let mut short = definition(Instrument::Single {
        clip: "short".into(),
    });
    short.name = "short".into();
    asset(&mut h, "short", short);
    let root = speak(
        &mut h,
        lines(vec![entry("hero", WILD, "short")], Some("fallback")),
        "hero",
        "calm",
    );
    assert_eq!(line_of(&h, root), "short");
    h.render(1024);
    wait_for_stop(&mut h, root);
    assert_eq!(h.events.child(root).unwrap(), None);

    say(&mut h, root, "villain", "calm");
    assert_eq!(line_of(&h, root), "fallback");
}

#[test]
fn a_stop_fades_the_line_and_the_event_outlasts_it() {
    let mut h = harness();
    let root = speak(
        &mut h,
        lines(vec![entry(WILD, WILD, "hero_calm")], None),
        "hero",
        "calm",
    );
    let child = h.events.child(root).unwrap().unwrap();
    h.render(64);
    h.events.stop(root, fade()).unwrap();
    h.tick();
    assert_eq!(h.events.state(child), EventState::Stopping);
    assert_eq!(h.events.state(root), EventState::Stopping);
    h.render(FADE_FRAMES + 64);
    wait_for_stop(&mut h, root);
    assert_eq!(h.events.state(child), EventState::Stopped);
}

#[test]
fn child_options_reach_the_line() {
    let mut h = harness();
    let mut line = definition(Instrument::Single {
        clip: "hero_calm".into(),
    });
    line.parameters = vec![ParameterDefinition {
        name: "weight".into(),
        kind: ParameterKind::Continuous {
            min: 0.0,
            max: 1.0,
            default: 0.0,
        },
        flags: ParameterFlags::empty(),
    }];
    asset(&mut h, "line", line);
    let mut dialogue = lines(vec![entry(WILD, WILD, "line")], None);
    dialogue.child.parameters = [("weight".to_string(), 0.75)].into_iter().collect();
    let root = speak(&mut h, dialogue, "hero", "calm");
    let child = h.events.child(root).unwrap().unwrap();
    assert_eq!(h.events.parameter(child, "weight"), Some(0.75));
}

#[test]
fn a_volume_set_on_the_event_reaches_its_line() {
    let mut h = harness();
    let root = speak(
        &mut h,
        lines(vec![entry(WILD, WILD, "hero_calm")], None),
        "hero",
        "calm",
    );
    h.render(64);
    h.events.set_volume(root, 0.5).unwrap();
    h.tick();
    h.render(FADE_FRAMES);
    level(&h.render(64), amplitude_of("hero_calm") * 0.5);
}

#[test]
fn a_pick_does_not_allocate() {
    let dialogue = lines(
        vec![
            weighted("hero_calm", 3.0),
            weighted("hero_any", 1.0),
            entry(WILD, WILD, "any_any"),
        ],
        Some("fallback"),
    );
    let mut random = Random::new(SEED);
    let pick = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        let path = dialogue
            .best_path(|argument| {
                Some(if argument == "speaker" {
                    "hero"
                } else {
                    "calm"
                })
            })
            .unwrap();
        std::hint::black_box(dialogue.weighted_entry(path, &mut random));
    });
    assert_eq!(pick.allocations, 0);
}

#[test]
fn a_playing_line_costs_what_a_nested_parent_costs() {
    let mut nested = harness();
    let root = begin(
        &mut nested,
        definition(Instrument::Nested {
            inherit_bus: false,
            inherit_parameters: false,
            event: "hero_calm".into(),
            parameters: Default::default(),
        }),
    );
    nested.tick();
    assert!(nested.events.child(root).unwrap().is_some());
    nested.render(64);
    nested.tick();
    nested.render(64);
    let idle =
        acacia_benchmark_support::counting_alloc::measure_memory_operations(|| nested.tick());

    let mut h = harness();
    let root = speak(
        &mut h,
        lines(
            vec![weighted("hero_calm", 1.0), weighted("hero_any", 1.0)],
            None,
        ),
        "hero",
        "calm",
    );
    let child = h.events.child(root).unwrap().unwrap();
    h.render(64);
    h.tick();
    h.render(64);
    let playing = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| h.tick());
    assert_eq!(playing.allocations, idle.allocations);
    assert_eq!(h.events.child(root).unwrap(), Some(child));
}

#[test]
fn a_line_inherits_the_bus_and_parameters_it_is_told_to() {
    let mut h = Harness::with_config(
        AudioConfig {
            buses: vec![BusConfig {
                name: "Voices".into(),
                id: Some(1),
                ..Default::default()
            }],
            ..Default::default()
        },
        256,
    );
    leaf(&mut h, "hero_calm", 0.5);
    let mut line = definition(Instrument::Single {
        clip: "hero_calm".into(),
    });
    line.parameters = vec![labeled("speaker", &["hero", "villain"])];
    asset(&mut h, "line", line);
    let mut dialogue = lines(vec![entry(WILD, WILD, "line")], None);
    dialogue.child.inherit_bus = true;
    dialogue.child.inherit_parameters = true;
    let mut event = speaking(dialogue);
    event.bus = "Voices".into();
    let root = h.events.create(Arc::new(event)).unwrap();
    say(&mut h, root, "villain", "calm");
    let child = h.events.child(root).unwrap().unwrap();
    assert_eq!(h.events.instance(child).unwrap().bus(), "Voices");
    assert_eq!(h.events.parameter_label(child, "speaker"), Some("villain"));
}
