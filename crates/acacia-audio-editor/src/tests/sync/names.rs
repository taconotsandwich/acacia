//! Every name a document holds, found and renamed.

use std::collections::BTreeMap;

use acacia_audio::{
    AudioBusBindings, AudioEventDefinition, AudioStateGroup, Automation, AutomationTarget,
    CurveShape, EventCommand, EventLayer, EventTransition, Instrument, ParameterDefinition,
    ParameterFlags, ParameterKind, TimelineAction,
};
use acacia_audio_device::{
    event::child_options::ChildOptions, event::dialogue::DIALOGUE_WILDCARD,
    event::dialogue::DialogueEntry, event::dialogue::DialogueEvent,
    event::layer_crossfade::LayerCrossfade, event::music_switch::MusicRuleMatch,
    event::music_switch::MusicSwitchContainer, event::music_switch::MusicTransitionRule,
    event::playlist::MusicPlaylist, event::playlist::PlaylistItem, event::stinger::Stinger,
    event::stinger::StingerTable, event::switch::SwitchCase, event::switch::SwitchContainer,
};

use super::catalog::uses_of;
use super::names::SyncTarget;
use super::project::ProjectDocuments;
use super::tests::{EVENT, event, merged};
use crate::document::FieldEdit;

const CLIP: &str = "project://assets/step.wav";
pub(super) const GROUP: &str = "type = \"acacia.audio.audiostategroup\"\nname = \"combat\"\ndefault_state = \"calm\"\n\n[[states]]\nname = \"calm\"\n\n[[states]]\nname = \"alert\"\n\n[[transitions]]\nfrom = \"calm\"\nto = \"alert\"\n\n[[transitions]]\nfrom = \"alert\"\nto = \"calm\"\n";
const TRANSITION: &str = "name = \"jump\"\n\n[destination]\ntype = \"marker\"\nname = \"start\"\n\n[[conditions]]\nparameter = \"throttle\"\nmin = 0.0\nmax = 1.0\n\n[instrument]\nclip = \"project://assets/step.wav\"\n\n[instrument.crossfade]\nparameter = \"throttle\"\nstart = 0.0\nend = 1.0\n";

pub(super) fn continuous(name: &str, max: f32, flags: ParameterFlags) -> ParameterDefinition {
    ParameterDefinition {
        name: name.to_string(),
        kind: ParameterKind::Continuous {
            min: 0.0,
            max,
            default: 0.0,
        },
        flags,
    }
}

pub(super) fn labeled(name: &str, labels: &[&str]) -> ParameterDefinition {
    ParameterDefinition {
        name: name.to_string(),
        kind: ParameterKind::Labeled {
            labels: labels.iter().map(ToString::to_string).collect(),
            default: 0,
        },
        flags: ParameterFlags::empty(),
    }
}

fn overrides() -> BTreeMap<String, f32> {
    BTreeMap::from([("throttle".to_string(), 1.0), ("other".to_string(), 2.0)])
}

fn child() -> ChildOptions {
    ChildOptions {
        parameters: overrides(),
        inherit_parameters: false,
        inherit_bus: false,
    }
}

fn cases(labels: &[&str]) -> Vec<SwitchCase> {
    labels
        .iter()
        .map(|label| SwitchCase {
            label: label.to_string(),
            event: CLIP.to_string(),
        })
        .collect()
}

pub(super) fn switch(parameter: &str, labels: &[&str]) -> Instrument {
    Instrument::Switch(SwitchContainer {
        parameter: parameter.to_string(),
        cases: cases(labels),
        default_event: None,
        crossfade: Default::default(),
        child: child(),
    })
}

pub(super) fn stingers(trigger: &str) -> StingerTable {
    StingerTable {
        entries: vec![Stinger {
            trigger: trigger.to_string(),
            event: CLIP.to_string(),
            sync: Default::default(),
            dont_repeat_seconds: 0.0,
        }],
    }
}

fn rule(from: MusicRuleMatch, to: MusicRuleMatch) -> MusicTransitionRule {
    MusicTransitionRule {
        from,
        to,
        sync: Default::default(),
        fade_out: Default::default(),
        fade_in: Default::default(),
        bridge: None,
        destination_marker: None,
    }
}

fn music(parameter: &str, labels: &[&str], rules: Vec<MusicTransitionRule>) -> Instrument {
    Instrument::MusicSwitch(MusicSwitchContainer {
        parameter: parameter.to_string(),
        cases: cases(labels),
        default_event: None,
        rules,
        stingers: stingers("hit"),
        child: child(),
    })
}

fn playlist() -> Instrument {
    Instrument::Playlist(MusicPlaylist {
        root: PlaylistItem::Segment {
            event: CLIP.to_string(),
            loop_count: 1,
            weight: 1.0,
        },
        stingers: stingers("hit"),
        child: child(),
    })
}

fn dialogue(arguments: &[&str], paths: &[&[&str]]) -> Instrument {
    Instrument::Dialogue(DialogueEvent {
        arguments: arguments.iter().map(ToString::to_string).collect(),
        entries: paths
            .iter()
            .map(|path| DialogueEntry {
                path: path.iter().map(ToString::to_string).collect(),
                event: CLIP.to_string(),
                weight: 1.0,
            })
            .collect(),
        fallback: None,
        child: child(),
    })
}

pub(super) fn command(command: EventCommand) -> Instrument {
    Instrument::Command { command }
}

fn set_parameter() -> EventCommand {
    EventCommand::SetParameter {
        event: CLIP.to_string(),
        parameter: "throttle".to_string(),
        value: 1.0,
    }
}

/// An event that names `throttle` everywhere an event outside its instrument can.
fn with_every_site(instrument: Instrument) -> AudioEventDefinition {
    let mut event = event();
    event
        .parameters
        .push(continuous("throttle", 1.0, ParameterFlags::empty()));
    event.automation.push(
        Automation::new(
            "throttle",
            AutomationTarget::Volume,
            vec![(0.0, 0.0), (1.0, 1.0)],
        )
        .unwrap(),
    );
    event.timeline.actions = [
        EventCommand::StartEvent {
            event: CLIP.to_string(),
            parameters: overrides(),
        },
        set_parameter(),
        EventCommand::SetGlobalParameter {
            parameter: "throttle".to_string(),
            value: 1.0,
        },
        EventCommand::StopEvent {
            event: CLIP.to_string(),
            fade: Default::default(),
        },
    ]
    .into_iter()
    .map(|command| TimelineAction {
        position_seconds: 0.0,
        command,
    })
    .collect();
    let transition: EventTransition = toml::from_str(TRANSITION).unwrap();
    event.timeline.transitions.push(transition);
    event.instrument = instrument;
    event
}

fn sites_of(target: &SyncTarget, event: &AudioEventDefinition) -> Vec<String> {
    let mut sites = Vec::new();
    target.visit_event(&mut event.clone(), &mut |site, _| sites.push(site));
    sites
}

fn text_of(event: &AudioEventDefinition) -> String {
    toml::Table::try_from(event).unwrap().to_string()
}

pub(super) fn group() -> AudioStateGroup {
    toml::from_str(GROUP).unwrap()
}

pub(super) fn project(events: Vec<(&str, AudioEventDefinition)>) -> ProjectDocuments {
    ProjectDocuments {
        events: events
            .into_iter()
            .map(|(path, event)| (path.to_string(), event))
            .collect(),
        ..ProjectDocuments::default()
    }
}

pub(super) fn parameter(name: &str) -> SyncTarget {
    SyncTarget::Parameter(name.to_string())
}

pub(super) fn event_with(parameters: Vec<ParameterDefinition>) -> AudioEventDefinition {
    let mut event = event();
    event.parameters = parameters;
    event
}

#[test]
fn a_rename_reaches_every_site_of_a_parameter() {
    let around = [
        "parameters[0].name",
        "automation[0].parameter",
        "timeline.actions[0].command.parameters.throttle",
        "timeline.actions[1].command.parameter",
        "timeline.actions[2].command.parameter",
        "timeline.transitions[0].conditions[0].parameter",
        "timeline.transitions[0].instrument.crossfade.parameter",
    ];
    let child_site = "instrument.child.parameters.throttle";
    let crossfaded = EventLayer {
        crossfade: Some(LayerCrossfade {
            parameter: "throttle".to_string(),
            start: 0.0,
            end: 1.0,
            fade_in: 0.0,
            fade_out: 0.0,
            shape: CurveShape::Linear,
        }),
        ..EventLayer::default()
    };
    let instruments: [(Instrument, &[&str]); 11] = [
        (
            Instrument::Single {
                clip: CLIP.to_string(),
            },
            &[],
        ),
        (command(set_parameter()), &["instrument.command.parameter"]),
        (
            command(EventCommand::StartEvent {
                event: CLIP.to_string(),
                parameters: overrides(),
            }),
            &["instrument.command.parameters.throttle"],
        ),
        (
            command(EventCommand::StopEvent {
                event: CLIP.to_string(),
                fade: Default::default(),
            }),
            &[],
        ),
        (
            Instrument::Nested {
                event: CLIP.to_string(),
                parameters: overrides(),
                inherit_parameters: false,
                inherit_bus: false,
            },
            &["instrument.parameters.throttle"],
        ),
        (
            Instrument::Layered {
                layers: vec![EventLayer::default(), crossfaded],
            },
            &["instrument.layers[1].crossfade.parameter"],
        ),
        (
            switch("throttle", &["a"]),
            &["instrument.parameter", child_site],
        ),
        (
            music("throttle", &["a"], Vec::new()),
            &["instrument.parameter", child_site],
        ),
        (playlist(), &[child_site]),
        (
            dialogue(&["other", "throttle"], &[&["a", "b"]]),
            &["instrument.arguments[1]", child_site],
        ),
        (
            Instrument::Snapshot {
                snapshot: CLIP.to_string(),
                duration_seconds: None,
            },
            &[],
        ),
    ];
    for (instrument, within) in instruments {
        let mut event = with_every_site(instrument);
        let expected: Vec<String> = around
            .iter()
            .chain(within)
            .map(ToString::to_string)
            .collect();
        let target = parameter("throttle");
        assert_eq!(sites_of(&target, &event), expected);

        target.rename_event(&mut event, "pace");
        let text = text_of(&event);
        assert!(!text.contains("throttle"), "{text}");
        assert!(sites_of(&target, &event).is_empty());
        assert_eq!(sites_of(&parameter("pace"), &event).len(), expected.len());
        // A name that was not asked for stays, as a key and as a value.
        assert!(text.contains("other"), "{text}");
    }
}

#[test]
fn a_rename_leaves_what_it_does_not_change() {
    let source = format!(
        "# Set by hand.\nunmodelled = 3\n{EVENT}\n[[parameters]]\nname = \"throttle\"\nkind = {{ type = \"continuous\", min = 0.0, max = 1.0, default = 0.0 }}\n\n[[automation]]\nparameter = \"throttle\"\ntarget = \"volume\"\npoints = [[0.0, 0.0], [1.0, 1.0]]\n"
    )
    .replace("[instrument]\n", "[instrument]\n# The step itself.\n");
    let target = parameter("throttle");
    let renamed = merged(&source, |event| target.rename_event(event, "pace"));
    assert!(!renamed.contains("throttle"), "{renamed}");
    assert_eq!(renamed.matches("\"pace\"").count(), 2, "{renamed}");
    for kept in [
        "# Set by hand.",
        "unmodelled = 3",
        "# Footsteps on every surface.",
        "# The step itself.",
    ] {
        assert!(renamed.contains(kept), "{kept}: {renamed}");
    }
    let mut expected: AudioEventDefinition = toml::from_str(&source).unwrap();
    target.rename_event(&mut expected, "pace");
    let read: AudioEventDefinition = toml::from_str(&renamed).unwrap();
    assert_eq!(read, expected);
}

#[test]
fn a_label_is_renamed_only_for_its_own_parameter() {
    let target = SyncTarget::Label {
        parameter: "surface".to_string(),
        label: "grass".to_string(),
    };
    let declared = |instrument| {
        let mut event = event_with(vec![
            labeled("surface", &["grass", "wood"]),
            labeled("mood", &["grass", "calm"]),
        ]);
        event.instrument = instrument;
        event
    };

    let mut switched = declared(switch("surface", &["grass", "wood"]));
    assert_eq!(
        sites_of(&target, &switched),
        ["parameters[0].kind.labels[0]", "instrument.cases[0].label"]
    );
    target.rename_event(&mut switched, "moss");
    let Instrument::Switch(container) = &switched.instrument else {
        panic!("still a switch");
    };
    assert_eq!(container.cases[0].label, "moss");
    assert_eq!(container.cases[1].label, "wood");
    assert!(matches!(
        &switched.parameters[1].kind,
        ParameterKind::Labeled { labels, .. } if labels[0] == "grass"
    ));

    // A switch on another parameter holds labels of that parameter.
    let other = declared(switch("mood", &["grass", "calm"]));
    assert_eq!(sites_of(&target, &other), ["parameters[0].kind.labels[0]"]);

    let mut scored = declared(music(
        "surface",
        &["grass", "wood"],
        vec![rule(
            MusicRuleMatch::Case {
                label: "grass".to_string(),
            },
            MusicRuleMatch::Any,
        )],
    ));
    assert_eq!(
        sites_of(&target, &scored),
        [
            "parameters[0].kind.labels[0]",
            "instrument.cases[0].label",
            "instrument.rules[0].from.label"
        ]
    );
    target.rename_event(&mut scored, "moss");
    let Instrument::MusicSwitch(container) = &scored.instrument else {
        panic!("still a music switch");
    };
    assert_eq!(
        container.rules[0].from,
        MusicRuleMatch::Case {
            label: "moss".to_string()
        }
    );
    assert_eq!(container.rules[0].to, MusicRuleMatch::Any);

    // A dialogue's column belongs to its argument, and the wildcard to nobody.
    let mut spoken = declared(dialogue(
        &["surface", "mood"],
        &[
            &["grass", "grass"],
            &[DIALOGUE_WILDCARD, "calm"],
            &["wood", DIALOGUE_WILDCARD],
        ],
    ));
    assert_eq!(
        sites_of(&target, &spoken),
        [
            "parameters[0].kind.labels[0]",
            "instrument.entries[0].path[0]"
        ]
    );
    target.rename_event(&mut spoken, "moss");
    let Instrument::Dialogue(container) = &spoken.instrument else {
        panic!("still a dialogue");
    };
    assert_eq!(container.entries[0].path, ["moss", "grass"]);
    assert_eq!(container.entries[1].path, [DIALOGUE_WILDCARD, "calm"]);
}

#[test]
fn a_trigger_is_renamed_in_every_stinger_table() {
    let target = SyncTarget::Trigger("hit".to_string());
    let mut timed = event();
    timed.timeline.stingers = stingers("hit");
    for (mut event, sites) in [
        (timed, vec!["timeline.stingers.entries[0].trigger"]),
        (
            {
                let mut scored = event();
                scored.instrument = music("surface", &["a"], Vec::new());
                scored
            },
            vec!["instrument.stingers.entries[0].trigger"],
        ),
        (
            {
                let mut listed = event();
                listed.instrument = playlist();
                listed.timeline.stingers = stingers("other");
                listed
            },
            vec!["instrument.stingers.entries[0].trigger"],
        ),
    ] {
        assert_eq!(sites_of(&target, &event), sites);
        target.rename_event(&mut event, "impact");
        let text = text_of(&event);
        assert!(text.contains("trigger = \"impact\""), "{text}");
        assert!(!text.contains("trigger = \"hit\""), "{text}");
    }
}

#[test]
fn a_state_renamed_keeps_its_group_valid() {
    let state = SyncTarget::State {
        group: "combat".to_string(),
        state: "calm".to_string(),
    };
    let documents = ProjectDocuments {
        state_groups: vec![("combat.acaciadata".to_string(), group())],
        ..ProjectDocuments::default()
    };
    let sites: Vec<String> = uses_of(&documents, &state)
        .into_iter()
        .map(|used| used.site)
        .collect();
    assert_eq!(
        sites,
        [
            "states[0].name",
            "default_state",
            "transitions[0].from",
            "transitions[1].to"
        ]
    );

    let mut renamed = group();
    state.rename_group(&mut renamed, "peace");
    renamed.validate().unwrap();
    assert_eq!(renamed.default_state, "peace");
    assert_eq!(renamed.states[1].name, "alert");

    // Another group's state of that name is another state.
    let mut other = group();
    other.name = "stealth".to_string();
    let before = other.clone();
    state.rename_group(&mut other, "peace");
    assert_eq!(other, before);

    let mut named = group();
    SyncTarget::StateGroup("combat".to_string()).rename_group(&mut named, "conflict");
    assert_eq!(named.name, "conflict");
    assert_eq!(named.default_state, "calm");
    named.validate().unwrap();

    // An event cannot name a state.
    let mut unrelated = with_every_site(switch("combat", &["calm"]));
    let before = unrelated.clone();
    state.rename_event(&mut unrelated, "peace");
    assert_eq!(unrelated, before);
}

#[test]
fn a_parameter_rename_reaches_the_mixers_bus_bindings() {
    let bindings: AudioBusBindings = toml::from_str(
        r#"
[[parameters]]
name = "speed"
flags = "GLOBAL"
kind = { type = "continuous", min = 0.0, max = 1.0, default = 0.0 }

[[parameters]]
name = "load"
flags = "GLOBAL"
kind = { type = "continuous", min = 0.0, max = 1.0, default = 0.0 }

[[bindings]]
parameter = "load"
target = { bus_volume = { bus = "Music" } }
points = [[0.0, 0.0], [1.0, 1.0]]

[[bindings]]
parameter = "speed"
target = { bus_volume = { bus = "Music" } }
points = [[0.0, 0.0], [1.0, 1.0]]

[[meters]]
bus = "Music"
parameter = "speed"
"#,
    )
    .unwrap();
    assert_eq!(
        parameter("speed").rename_mixer(&bindings, "pace"),
        vec![
            FieldEdit::set("bus_bindings.parameters[0].name", "pace"),
            FieldEdit::set("bus_bindings.bindings[1].parameter", "pace"),
            FieldEdit::set("bus_bindings.meters[0].parameter", "pace"),
        ]
    );
    assert_eq!(parameter("rain").rename_mixer(&bindings, "pace"), vec![]);
    let trigger = SyncTarget::Trigger("speed".to_string());
    assert_eq!(trigger.rename_mixer(&bindings, "pace"), vec![]);
}
