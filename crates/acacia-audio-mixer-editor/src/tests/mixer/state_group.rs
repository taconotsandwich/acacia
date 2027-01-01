//! State group edits: each comes out as a group the runtime's rules accept and a
//! name nothing dangles from, or as a refusal that leaves the text alone.

use acacia_audio::{AudioFade, AudioStateGroup, CurveShape};

use crate::mixer::MixerDocumentError;
use crate::mixer::state_group::{
    parse_fade, plan_add_state, plan_map_snapshot, plan_remove_state, plan_remove_transition, plan_rename_state,
    plan_set_default_state, plan_set_default_transition, plan_set_transition, states_text, transitions_text,
};

const GROUP: &str = "# the fight music\ntype = \"acacia.audio.audiostategroup\"\nname = \"combat\"\nfuture_key = \"kept\"\ndefault_state = \"calm\"\n\n[[states]]\nname = \"calm\"\n\n[[states]]\nname = \"alert\"\nsnapshot = \"project://assets/audio/underwater.acaciadata\"\n";
const SNAPSHOT: &str = "project://assets/audio/duck.acaciadata";

fn read(text: &str) -> AudioStateGroup {
    let group: AudioStateGroup = toml::from_str(text).unwrap();
    group.validate().unwrap();
    group
}

#[test]
fn states_snapshots_and_transitions_reach_the_file_and_leave_the_rest() {
    let text = plan_add_state(GROUP, "panic").unwrap();
    let text = plan_map_snapshot(&text, "panic", Some(SNAPSHOT.to_string())).unwrap();
    let text = plan_set_transition(&text, "calm", "panic", AudioFade::ease_in(0.5)).unwrap();
    let text = plan_set_default_transition(&text, AudioFade::linear(0.25)).unwrap();
    let text = plan_set_default_state(&text, "alert").unwrap();

    let group = read(&text);
    assert_eq!(group.states.len(), 3);
    assert_eq!(group.default_state, "alert");
    assert_eq!(group.states[2].snapshot.as_deref(), Some(SNAPSHOT));
    assert_eq!(group.default_transition, AudioFade::linear(0.25));
    assert_eq!(group.transitions[0].fade, AudioFade::ease_in(0.5));
    assert!(text.contains("# the fight music"), "{text}");
    assert!(text.contains("future_key = \"kept\""), "{text}");

    let states = states_text(&group, |_| None);
    assert!(
        states.contains("alert (default): holds project://assets/audio/underwater.acaciadata"),
        "{states}"
    );
    assert!(states.contains("calm: leaves the mix as authored"), "{states}");
    let table = transitions_text(&group);
    assert!(table.contains("Default: 0.25 s linear"), "{table}");
    assert!(table.contains("calm to panic: 0.5 s ease_in"), "{table}");
    assert!(table.contains("panic to calm: default"), "{table}");

    // A second fade for a pair replaces it, and clearing a map keeps the state.
    let again = plan_set_transition(&text, "calm", "panic", AudioFade::linear(1.0)).unwrap();
    let again = plan_map_snapshot(&again, "panic", None).unwrap();
    let group = read(&again);
    assert_eq!(group.transitions.len(), 1);
    assert_eq!(group.transitions[0].fade, AudioFade::linear(1.0));
    assert_eq!(group.states[2].snapshot, None);

    let fewer = plan_remove_transition(&again, "calm", "panic").unwrap();
    let fewer = plan_remove_state(&fewer, "panic").unwrap();
    let group = read(&fewer);
    assert!(group.transitions.is_empty());
    assert_eq!(group.states.len(), 2);
}

#[test]
fn a_rename_follows_every_place_the_group_says_the_name() {
    let text = plan_set_transition(GROUP, "calm", "alert", AudioFade::linear(0.5)).unwrap();
    let text = plan_set_transition(&text, "alert", "calm", AudioFade::linear(1.0)).unwrap();
    let group = read(&plan_rename_state(&text, "calm", "quiet").unwrap());
    assert_eq!(group.default_state, "quiet");
    assert_eq!(group.states[0].name, "quiet");
    assert_eq!(group.transitions[0].from, "quiet");
    assert_eq!(group.transitions[1].to, "quiet");
}

#[test]
fn a_name_that_would_dangle_is_refused() {
    let with_fade = plan_set_transition(GROUP, "calm", "alert", AudioFade::linear(0.5)).unwrap();
    assert!(matches!(
        plan_remove_state(GROUP, "calm"),
        Err(MixerDocumentError::CannotRemoveDefaultState { ref name }) if name == "calm"
    ));
    assert!(matches!(
        plan_remove_state(GROUP, "panic"),
        Err(MixerDocumentError::MissingState { ref name }) if name == "panic"
    ));
    assert!(matches!(
        plan_remove_state(&with_fade, "alert"),
        Err(MixerDocumentError::StateUsedByTransitions { ref name, ref transitions })
            if name == "alert" && transitions == "calm to alert"
    ));
    assert!(matches!(
        plan_rename_state(GROUP, "panic", "x"),
        Err(MixerDocumentError::MissingState { ref name }) if name == "panic"
    ));
    assert!(matches!(
        plan_map_snapshot(GROUP, "panic", None),
        Err(MixerDocumentError::MissingState { ref name }) if name == "panic"
    ));
    assert!(matches!(
        plan_remove_transition(GROUP, "calm", "alert"),
        Err(MixerDocumentError::MissingTransition { ref from, ref to }) if from == "calm" && to == "alert"
    ));
    for (refused, says) in [
        (plan_add_state(GROUP, "calm"), "duplicate state"),
        (plan_add_state(GROUP, ""), "must not be empty"),
        (plan_rename_state(GROUP, "calm", "alert"), "duplicate state"),
        (plan_set_default_state(GROUP, "panic"), "default_state"),
        (
            plan_map_snapshot(GROUP, "calm", Some(String::new())),
            "must not be empty",
        ),
        (
            plan_set_transition(GROUP, "calm", "panic", AudioFade::IMMEDIATE),
            "unknown state 'panic'",
        ),
        (
            plan_set_transition(GROUP, "panic", "calm", AudioFade::IMMEDIATE),
            "unknown state 'panic'",
        ),
        (
            plan_set_transition(GROUP, "calm", "calm", AudioFade::IMMEDIATE),
            "must differ",
        ),
        (
            plan_set_transition(GROUP, "calm", "alert", AudioFade::linear(-1.0)),
            "non-negative",
        ),
    ] {
        let refused = refused.unwrap_err().to_string();
        assert!(refused.contains(says), "{refused} does not say {says}");
    }
}

#[test]
fn a_reference_with_a_problem_is_shown_and_stays() {
    let group = read(GROUP);
    let states = states_text(&group, |_| Some("No asset is at it.".to_string()));
    assert!(states.contains("underwater.acaciadata: No asset is at it."), "{states}");
}

#[test]
fn a_fade_reads_each_shape_and_refuses_what_is_not_one() {
    assert_eq!(parse_fade("0.5", "").unwrap(), AudioFade::linear(0.5));
    for (name, shape) in [
        ("linear", CurveShape::Linear),
        ("ease_in", CurveShape::EaseIn),
        ("ease_out", CurveShape::EaseOut),
        ("s_curve", CurveShape::SCurve),
    ] {
        assert_eq!(parse_fade("1", name).unwrap().shape, shape);
    }
    let refused = parse_fade("soon", "").unwrap_err();
    assert!(
        matches!(refused, MixerDocumentError::InvalidFadeSeconds { .. }),
        "{refused}"
    );
    let refused = parse_fade("1", "wobble").unwrap_err();
    assert!(
        matches!(refused, MixerDocumentError::InvalidFadeShape { expected, .. } if expected.contains("s_curve")),
        "{refused}"
    );
}

/// The page's add button saves the state typed, as one undo step.
#[test]
fn a_click_on_add_saves_the_state_typed() {
    use acacia_audio_session_editor::catalog::STATE_GROUP_DATA_TYPE;
    use acacia_audio_session_editor::document::DocumentSession;

    use crate::editor::{Action, Assets, Editor, act_on, panel};

    const PATH: &str = "assets/audio/combat.acaciadata";
    let assets = Assets::default().with(
        "combat",
        PATH,
        concat!(
            "type = \"acacia.audio.audiostategroup\"\nname = \"combat\"\n",
            "default_state = \"calm\"\n\n[[states]]\nname = \"calm\"\n",
        ),
    );
    let editor = Editor::over(&assets).with_panel_window();
    editor.inside(|| {
        let mut document = DocumentSession::open_asset("combat", PATH).unwrap();
        let actions = [
            Action::typed("mixer-state-group-state", "panic"),
            Action::clicked("mixer-state-group-add"),
        ];
        let mut panel = panel(STATE_GROUP_DATA_TYPE, "acacia-audio.mixer.state-group");
        act_on(&mut *panel, &mut document, &actions).unwrap();
        assert_eq!(document.diagnostics(), []);
    });
    let names: Vec<String> = read(&assets.text("combat"))
        .states
        .into_iter()
        .map(|state| state.name)
        .collect();
    assert_eq!(names, ["calm", "panic"]);
}
