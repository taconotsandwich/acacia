//! Bus bindings: the global rule, what a plan writes, what renames and removals
//! owe the table, and what a game makes of one, conflicts included.

use std::cell::RefCell;
use std::sync::Arc;
use std::time::Instant;

use acacia_app::App;
use acacia_audio::{
    Audio, AudioEventParameterFlags, AudioEventParameterInfo, AudioEvents, AudioInspection, AudioLiveContext,
    AudioLiveEdit, AudioMixer, AudioMixerSettings, AudioPlugin, Automation, AutomationTarget, ParameterKind,
    engine::AudioState,
};
use acacia_audio_effects::CurveShape;
use acacia_loader::AssetLoaderPlugin;

use super::console::NoGame;
use crate::mixer::bus_bindings::{
    continuous_parameter, parse_points, parse_scope, parse_shape, parse_target, plan_remove_binding,
    plan_remove_binding_parameter, plan_remove_meter, plan_set_binding, plan_set_binding_parameter, plan_set_meter,
};
use crate::mixer::bus_bindings_view::{
    binding_problems, bindings_text, global_conflicts, live_bindings_text, send_bindings,
};
use crate::mixer::plans::{plan_remove_bus, plan_rename_bus};
use crate::mixer::rack::{plan_move_effect, plan_remove_effect};
use crate::mixer::{LiveMixError, MixSource, MixerPlanError};
use acacia_audio_session_editor::catalog::load_mixer;
use acacia_audio_session_editor::document::FieldEdit;
use acacia_audio_session_editor::live::LiveObservation;

const BARE: &str = "type = \"acacia.audio.audiomixersettings\"\n\n[[buses]]\nname = \"Music\"\nid = 1\n\n[[buses.effects]]\ntype = \"Gain\"\n\n[[buses.effects]]\ntype = \"Gain\"\n\n[[buses.effects]]\ntype = \"Gain\"\n\n[[buses]]\nname = \"Voice\"\nid = 2\n";

const TABLE: &str = r#"
[bus_bindings]

[[bus_bindings.parameters]]
name = "Level"
flags = "GLOBAL"
kind = { type = "continuous", min = 0.0, max = 1.0, default = 0.5 }

[[bus_bindings.parameters]]
name = "Loudness"
flags = "GLOBAL"
kind = { type = "continuous", min = -60.0, max = 0.0, default = -60.0 }

[[bus_bindings.parameters]]
name = "Steps"
flags = "GLOBAL"
kind = { type = "discrete", min = 0, max = 3, default = 1 }

[[bus_bindings.parameters]]
name = "Unused"
flags = "GLOBAL"
kind = { type = "continuous", min = 0.0, max = 1.0, default = 0.0 }

[[bus_bindings.bindings]]
parameter = "Level"
points = [[0.0, 0.0], [1.0, 1.0]]
target = { bus_volume = { bus = "Music" } }

[[bus_bindings.bindings]]
parameter = "Level"
points = [[0.0, 0.0], [1.0, 1.0]]
target = { bus_send_level = { bus = "Music", target_bus = "Voice" } }

[[bus_bindings.bindings]]
parameter = "Level"
points = [[0.0, 0.0], [1.0, 1.0]]
target = { bus_effect_param = { bus = "Music", slot = 1, index = 0 } }

[[bus_bindings.meters]]
bus = "Voice"
parameter = "Loudness"
"#;

fn bound() -> String {
    format!("{BARE}{TABLE}")
}

fn set(path: &str, value: &str) -> FieldEdit {
    FieldEdit::set(path, value)
}

fn level(max: f32) -> AudioEventParameterInfo {
    continuous_parameter("Level", "global", 0.0, max, 0.0).unwrap()
}

fn on_voice(parameter: &str) -> Automation {
    let target = AutomationTarget::BusVolume {
        bus: "Voice".to_string(),
    };
    Automation::new(parameter, target, vec![(0.0, 0.0), (1.0, 2.0)]).unwrap()
}

#[test]
fn only_a_global_parameter_can_be_bound() {
    assert_eq!(parse_scope("").unwrap(), AudioEventParameterFlags::GLOBAL);
    assert_eq!(parse_scope("global").unwrap(), AudioEventParameterFlags::GLOBAL);
    for scope in ["instance", "owner"] {
        let refused = parse_scope(scope).unwrap_err();
        assert!(
            matches!(refused, MixerPlanError::NonGlobalBindingScope { scope: ref s } if s == scope),
            "{refused}"
        );
        assert!(continuous_parameter("X", scope, 0.0, 1.0, 0.0).is_err());
    }
    assert!(matches!(
        parse_scope("sometimes"),
        Err(MixerPlanError::InvalidParameterScope { ref value }) if value == "sometimes"
    ));
    assert!(matches!(
        continuous_parameter("", "", 0.0, 1.0, 0.0),
        Err(MixerPlanError::EmptyParameterName)
    ));

    // And a file written by hand is held to the same rule, on the page too.
    let scoped = bound().replacen("flags = \"GLOBAL\"", "flags = \"\"", 1);
    let problem = load_mixer(&scoped).unwrap_err().to_string();
    assert!(problem.contains("must read a global parameter"), "{problem}");
    assert!(bindings_text(&scoped).contains("must read a global parameter"));
    let scoped_again = plan_set_binding_parameter(&scoped, &level(1.0)).unwrap_err();
    assert!(
        scoped_again.to_string().contains("must read a global parameter"),
        "{scoped_again}"
    );
}

#[test]
fn a_parameter_is_planned_new_and_then_in_place() {
    assert_eq!(
        plan_set_binding_parameter(BARE, &level(2.0)).unwrap(),
        vec![
            set("bus_bindings", "{}"),
            set("bus_bindings.parameters", "[]"),
            FieldEdit::Add {
                path: "bus_bindings.parameters".to_string()
            },
            set("bus_bindings.parameters[0].name", "Level"),
            set("bus_bindings.parameters[0].flags", "GLOBAL"),
            set("bus_bindings.parameters[0].kind.type", "continuous"),
            set("bus_bindings.parameters[0].kind.min", "0"),
            set("bus_bindings.parameters[0].kind.max", "2"),
            set("bus_bindings.parameters[0].kind.default", "0"),
        ],
    );
    assert_eq!(
        plan_set_binding_parameter(&bound(), &level(2.0)).unwrap(),
        vec![
            set("bus_bindings.parameters[0].kind.min", "0"),
            set("bus_bindings.parameters[0].kind.max", "2"),
            set("bus_bindings.parameters[0].kind.default", "0"),
        ],
    );
    let default_out = continuous_parameter("Hot", "", 0.0, 1.0, 4.0).unwrap();
    assert!(plan_set_binding_parameter(BARE, &default_out).is_err());
}

#[test]
fn a_range_the_page_cannot_write_is_shown_and_left_as_written() {
    let text = bound();
    let shown = bindings_text(&text);
    assert!(
        shown.contains("Steps: discrete from 0 to 3, default 1, as written"),
        "{shown}"
    );
    let steps = continuous_parameter("Steps", "", 0.0, 3.0, 1.0).unwrap();
    let refused = plan_set_binding_parameter(&text, &steps).unwrap_err();
    assert!(
        matches!(refused, MixerPlanError::NonContinuousParameter { name: Some(ref n) } if n == "Steps"),
        "{refused}"
    );
    let kept = load_mixer(&text).unwrap().bus_bindings.parameters[2].clone();
    assert!(matches!(
        kept.kind,
        ParameterKind::Discrete {
            min: 0,
            max: 3,
            default: 1
        }
    ));
}

#[test]
fn a_parameter_in_use_stays_and_a_free_one_goes() {
    let text = bound();
    let driving = plan_remove_binding_parameter(&text, "Level").unwrap_err();
    assert!(
        matches!(
            driving,
            MixerPlanError::BindingParameterDrivesTarget { ref target, .. } if target.contains("volume of Music")
        ),
        "{driving}"
    );
    let fed = plan_remove_binding_parameter(&text, "Loudness").unwrap_err();
    assert!(
        matches!(
            fed,
            MixerPlanError::BindingParameterFedByMeter { ref bus, .. } if bus == "Voice"
        ),
        "{fed}"
    );
    assert!(plan_remove_binding_parameter(&text, "Gone").is_err());
    assert_eq!(
        plan_remove_binding_parameter(&text, "Unused").unwrap(),
        vec![FieldEdit::Remove {
            path: "bus_bindings.parameters".to_string(),
            index: 3
        }],
    );
}

#[test]
fn a_binding_is_planned_on_its_target_and_replaced_there() {
    let text = bound();
    let mut curved = on_voice("Level");
    curved.shape = CurveShape::SCurve;
    assert_eq!(
        plan_set_binding(&text, &curved).unwrap(),
        vec![
            FieldEdit::Add {
                path: "bus_bindings.bindings".to_string()
            },
            set("bus_bindings.bindings[3].target.bus_volume", "{}"),
            set("bus_bindings.bindings[3].target.bus_volume.bus", "Voice"),
            set("bus_bindings.bindings[3].parameter", "Level"),
            FieldEdit::Add {
                path: "bus_bindings.bindings[3].points".to_string()
            },
            set("bus_bindings.bindings[3].points[0]", "0, 0"),
            FieldEdit::Add {
                path: "bus_bindings.bindings[3].points".to_string()
            },
            set("bus_bindings.bindings[3].points[1]", "1, 2"),
            set("bus_bindings.bindings[3].shape", "s_curve"),
        ],
    );

    let target = AutomationTarget::BusVolume {
        bus: "Music".to_string(),
    };
    let again = Automation::new("Level", target, vec![(0.0, 1.0)]).unwrap();
    assert_eq!(
        plan_set_binding(&text, &again).unwrap(),
        vec![
            set("bus_bindings.bindings[0].points", "[]"),
            set("bus_bindings.bindings[0].parameter", "Level"),
            FieldEdit::Add {
                path: "bus_bindings.bindings[0].points".to_string()
            },
            set("bus_bindings.bindings[0].points[0]", "0, 1"),
            set("bus_bindings.bindings[0].shape", ""),
        ],
    );

    assert_eq!(
        plan_remove_binding(&text, 1).unwrap(),
        vec![FieldEdit::Remove {
            path: "bus_bindings.bindings".to_string(),
            index: 1
        }],
    );
    assert!(plan_remove_binding(&text, 9).is_err());
}

#[test]
fn a_binding_on_what_the_mix_lacks_is_refused() {
    let text = bound();
    let undeclared = plan_set_binding(&text, &on_voice("Mood")).unwrap_err();
    assert!(undeclared.to_string().contains("Mood"), "{undeclared}");

    let refused = |target: AutomationTarget| {
        let binding = Automation::new("Level", target, vec![(0.0, 0.0)]).unwrap();
        plan_set_binding(&text, &binding).unwrap_err()
    };
    let bus = |name: &str| name.to_string();
    let gone = refused(AutomationTarget::BusVolume { bus: bus("Band") });
    assert!(
        matches!(gone, MixerPlanError::MissingBus { ref bus } if bus == "Band"),
        "{gone}"
    );
    let to_gone = refused(AutomationTarget::BusSendLevel {
        bus: bus("Music"),
        target_bus: bus("Band"),
    });
    assert!(
        matches!(to_gone, MixerPlanError::MissingBus { ref bus } if bus == "Band"),
        "{to_gone}"
    );
    let to_itself = refused(AutomationTarget::BusSendLevel {
        bus: bus("Music"),
        target_bus: bus("Music"),
    });
    assert!(to_itself.to_string().contains("send to itself"), "{to_itself}");
    let empty = refused(AutomationTarget::BusEffectParam {
        bus: bus("Music"),
        slot: 7,
        index: 0,
    });
    assert!(
        matches!(empty, MixerPlanError::MissingBusEffect { ref bus, slot: 7 } if bus == "Music"),
        "{empty}"
    );
    let past = refused(AutomationTarget::BusEffectParam {
        bus: bus("Music"),
        slot: 0,
        index: 200,
    });
    assert!(
        matches!(past, MixerPlanError::MissingEffectParameterIndex { index: 200, .. }),
        "{past}"
    );
}

#[test]
fn a_meter_feeds_a_continuous_parameter_one_to_a_bus() {
    let text = bound();
    let edits = plan_set_meter(&text, "Music", "Unused", 5.0, 50.0).unwrap();
    assert_eq!(
        edits[..3],
        [
            FieldEdit::Add {
                path: "bus_bindings.meters".to_string()
            },
            set("bus_bindings.meters[1].bus", "Music"),
            set("bus_bindings.meters[1].parameter", "Unused"),
        ],
    );
    assert!(edits.contains(&set("bus_bindings.meters[1].envelope.attack_ms", "5")));
    assert!(edits.contains(&set("bus_bindings.meters[1].envelope.release_ms", "50")));
    assert!(edits.contains(&set("bus_bindings.meters[1].envelope.mode", "Peak")));

    let replaced = plan_set_meter(&text, "Voice", "Unused", 5.0, 50.0).unwrap();
    assert_eq!(replaced[0], set("bus_bindings.meters[0].bus", "Voice"));

    let steps = plan_set_meter(&text, "Music", "Steps", 5.0, 50.0).unwrap_err();
    assert!(steps.to_string().contains("must be continuous"), "{steps}");
    assert!(plan_set_meter(&text, "Band", "Unused", 5.0, 50.0).is_err());
    assert!(plan_remove_meter(&text, 0).is_ok());
    assert!(plan_remove_meter(&text, 4).is_err());
}

#[test]
fn a_renamed_bus_takes_the_table_along_and_a_named_one_stays() {
    let text = bound();
    let edits = plan_rename_bus(&text, "Music", "Score").unwrap();
    for path in [
        "bus_bindings.bindings[0].target.bus_volume.bus",
        "bus_bindings.bindings[1].target.bus_send_level.bus",
        "bus_bindings.bindings[2].target.bus_effect_param.bus",
    ] {
        assert!(edits.contains(&set(path, "Score")), "{path} {edits:?}");
    }
    let voice = plan_rename_bus(&text, "Voice", "Lines").unwrap();
    for path in [
        "bus_bindings.bindings[1].target.bus_send_level.target_bus",
        "bus_bindings.meters[0].bus",
    ] {
        assert!(voice.contains(&set(path, "Lines")), "{path} {voice:?}");
    }

    let named = plan_remove_bus(&text, &[], "Voice").unwrap_err();
    assert!(
        matches!(
            named,
            MixerPlanError::BusStillNamed { ref by, .. } if by.contains("a binding on the send")
        ),
        "{named}"
    );
}

#[test]
fn a_rename_leaves_the_bindings_of_other_buses_as_they_are() {
    assert_eq!(
        plan_rename_bus(&bound(), "Voice", "Lines").unwrap(),
        vec![
            set("buses[1].name", "Lines"),
            set("bus_bindings.bindings[1].target.bus_send_level.target_bus", "Lines"),
            set("bus_bindings.meters[0].bus", "Lines"),
        ]
    );
}

#[test]
fn a_chain_keeps_the_effects_a_binding_writes_where_they_are() {
    let text = bound();
    let shifts = plan_remove_effect(&text, "Music", 0).unwrap_err();
    assert!(
        matches!(
            shifts,
            MixerPlanError::EffectSlotBound { ref bus, slot: 1, .. } if bus == "Music"
        ),
        "{shifts}"
    );
    assert!(plan_remove_effect(&text, "Music", 1).is_err());
    assert!(plan_remove_effect(&text, "Music", 2).is_ok());
    assert!(plan_move_effect(&text, "Music", 0, 2).is_err());
    assert!(plan_move_effect(&text, "Music", 2, 1).is_err());
    assert!(plan_remove_effect(BARE, "Music", 0).is_ok());

    // A rack works on a file with an effect the runtime does not know, and the
    // rule holds there too.
    let unknown = text.replacen("type = \"Gain\"", "type = \"FutureVerb\"", 1);
    assert!(load_mixer(&unknown).is_err());
    let shifts = plan_remove_effect(&unknown, "Music", 0).unwrap_err();
    assert!(
        matches!(
            shifts,
            MixerPlanError::EffectSlotBound { ref bus, slot: 1, .. } if bus == "Music"
        ),
        "{shifts}"
    );
    assert!(plan_move_effect(&unknown, "Music", 2, 1).is_err());
    assert!(plan_remove_effect(&unknown, "Music", 2).is_ok());
    let free = BARE.replacen("type = \"Gain\"", "type = \"FutureVerb\"", 1);
    assert!(plan_remove_effect(&free, "Music", 0).is_ok());
}

#[test]
fn what_the_page_types_parses_or_says_why_not() {
    assert_eq!(parse_points("0=0, 1 = 2.5,").unwrap(), vec![(0.0, 0.0), (1.0, 2.5)]);
    assert!(matches!(
        parse_points("0:0"),
        Err(MixerPlanError::InvalidCurvePoint { .. })
    ));
    assert_eq!(parse_shape("").unwrap(), CurveShape::Linear);
    assert_eq!(parse_shape("s_curve").unwrap(), CurveShape::SCurve);
    assert!(matches!(
        parse_shape("wobbly"),
        Err(MixerPlanError::InvalidCurveShape { .. })
    ));
    assert_eq!(
        parse_target("volume", "Music", "", "", "").unwrap(),
        AutomationTarget::BusVolume {
            bus: "Music".to_string()
        },
    );
    assert_eq!(
        parse_target("effect", "Music", "", "1", "2").unwrap(),
        AutomationTarget::BusEffectParam {
            bus: "Music".to_string(),
            slot: 1,
            index: 2
        },
    );
    assert!(matches!(
        parse_target("effect", "Music", "", "first", "2"),
        Err(MixerPlanError::InvalidBindingIndex { .. })
    ));
    assert!(matches!(
        parse_target("pan", "Music", "", "", ""),
        Err(MixerPlanError::InvalidBindingTargetKind { .. })
    ));
}

#[test]
fn the_table_reads_back_and_names_what_it_lost() {
    let text = bound();
    let shown = bindings_text(&text);
    assert!(shown.contains("Level: continuous from 0 to 1, default 0.5"), "{shown}");
    assert!(
        shown.contains("0. Level drives the volume of Music: 0=0, 1=1 linear"),
        "{shown}"
    );
    assert!(
        shown.contains("1. Level drives the send from Music to Voice"),
        "{shown}"
    );
    assert!(
        shown.contains("2. Level drives the effect 1 parameter 0 of Music"),
        "{shown}"
    );
    assert!(shown.contains("0. Voice feeds Loudness"), "{shown}");
    assert!(binding_problems(&text).is_empty());

    let lost = text
        .replace("bus_volume = { bus = \"Music\" }", "bus_volume = { bus = \"Band\" }")
        .replace("slot = 1", "slot = 6")
        .replacen("bus = \"Voice\"\nparameter", "bus = \"Gone\"\nparameter", 1);
    let problems = binding_problems(&lost);
    assert!(
        problems[0].contains("Binding 0: The mixer declares no bus 'Band'"),
        "{problems:?}"
    );
    assert!(
        problems[1].contains("Binding 2: Bus 'Music' has no effect at position 6"),
        "{problems:?}"
    );
    assert!(
        problems[2].contains("Meter 0: The mixer declares no bus 'Gone'"),
        "{problems:?}"
    );
}

#[test]
fn a_global_declared_differently_elsewhere_is_a_conflict() {
    let place = |parameter: AudioEventParameterInfo| ("assets/a.acaciadata".to_string(), parameter);
    let conflicts = global_conflicts(&[level(1.0)], &[place(level(2.0))]);
    assert_eq!(conflicts.len(), 1);
    assert!(
        conflicts[0].contains("conflicting global parameter definitions"),
        "{conflicts:?}"
    );
    assert!(conflicts[0].contains("assets/a.acaciadata"), "{conflicts:?}");

    assert!(global_conflicts(&[level(1.0)], &[place(level(1.0))]).is_empty());
    let instance = AudioEventParameterInfo {
        flags: AudioEventParameterFlags::empty(),
        ..level(2.0)
    };
    assert!(global_conflicts(&[level(1.0)], &[place(instance)]).is_empty());
    let other = continuous_parameter("Other", "", 0.0, 2.0, 0.0).unwrap();
    assert!(global_conflicts(&[level(1.0)], &[place(other)]).is_empty());
}

/// A game with its events, which hold the table a send replaces.
struct Running {
    audio: RefCell<(AudioState, AudioMixer, AudioEvents)>,
    _app: App,
}

impl Running {
    fn new() -> Self {
        let mut app = App::new();
        app.add_plugin(AssetLoaderPlugin);
        app.add_resource(load_mixer(BARE).unwrap());
        app.add_plugin(AudioPlugin::without_output());
        let state = AudioState::from_audio(app.world.remove_resource::<Audio>().unwrap());
        let mixer = app.world.remove_resource::<AudioMixer>().unwrap();
        let events = app.world.remove_resource::<AudioEvents>().unwrap();
        Self {
            audio: RefCell::new((state, mixer, events)),
            _app: app,
        }
    }

    fn held(&self) -> acacia_audio::AudioBusBindings {
        self.audio.borrow().2.audio_bus_bindings().clone()
    }
}

impl MixSource for Running {
    fn update(&self) {}

    fn observation(&self) -> Option<Arc<LiveObservation>> {
        let audio = self.audio.borrow();
        Some(Arc::new(LiveObservation {
            sequence: 0,
            runtime: 0,
            received_at: Instant::now(),
            snapshot: Box::new(AudioInspection::capture(&audio.0, &audio.1, Some(&audio.2), None)),
        }))
    }

    fn send(&self, edit: AudioLiveEdit) -> Result<(), LiveMixError> {
        let mut audio = self.audio.borrow_mut();
        let (audio, mixer, events) = &mut *audio;
        edit.apply(&mut AudioLiveContext {
            audio,
            mixer,
            events: Some(events),
            beat: None,
            input: None,
            processors: None,
            capture: None,
        })
        .map(|_| ())
        .map_err(LiveMixError::Audio)
    }

    fn refusal(&self) -> Option<String> {
        None
    }
}

#[test]
fn a_game_takes_the_table_and_refuses_a_conflicting_one() {
    let game = Running::new();
    let text = bound();
    send_bindings(&game, &text).unwrap();
    let declared: AudioMixerSettings = load_mixer(&text).unwrap();
    assert_eq!(game.held(), declared.bus_bindings);

    let seen = game.observation().unwrap();
    let shown = live_bindings_text(&seen.snapshot);
    assert!(shown.contains("Level drives the volume of Music"), "{shown}");
    assert!(shown.contains("Voice feeds Loudness"), "{shown}");

    let moved = text.replacen("max = 1.0", "max = 2.0", 1);
    let refused = send_bindings(&game, &moved).unwrap_err();
    assert!(
        refused.to_string().contains("conflicting global parameter definitions"),
        "{refused}"
    );
    assert_eq!(game.held(), declared.bus_bindings);

    assert!(matches!(
        send_bindings(&NoGame, &text),
        Err(LiveMixError::NoGame { .. })
    ));
}
