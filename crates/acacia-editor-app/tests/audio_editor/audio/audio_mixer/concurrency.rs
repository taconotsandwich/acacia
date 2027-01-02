//! The concurrency page: a group reaches the file and comes back from it, one edit
//! is one undo step, and what conflicts shows.

use acacia_audio::{
    AudioConcurrencyDucking, AudioConcurrencyRule, AudioConcurrencySettings, AudioDuckingMode, AudioFade, CurveShape,
};
use acacia_audio_session_editor::catalog::load_mixer;

use super::{DIAGNOSTICS, MIXER_PATH, MIXER_WINDOW, REDO, UNDO};
use crate::audio_documents::Documents;
use crate::managed_session_turn;

const GROUPS: &str = "mixer-concurrency-groups";
const PROBLEMS: &str = "mixer-concurrency-problems";
const NAME: &str = "mixer-concurrency-name";
const MAX_COUNT: &str = "mixer-concurrency-max-count";
const RULE: &str = "mixer-concurrency-rule";
const OWNER: &str = "mixer-concurrency-owner";
const RETRIGGER: &str = "mixer-concurrency-retrigger";
const FADE: &str = "mixer-concurrency-fade";
const SHAPE: &str = "mixer-concurrency-shape";
const DUCK_SCALE: &str = "mixer-concurrency-duck-scale";
const DUCK_MODE: &str = "mixer-concurrency-duck-mode";
const DUCK_ATTACK: &str = "mixer-concurrency-duck-attack";
const DUCK_RECOVERY: &str = "mixer-concurrency-duck-recovery";
const DUCK_RECOVERS: &str = "mixer-concurrency-duck-recovers";
const SET: &str = "mixer-concurrency-set";
const REMOVE: &str = "mixer-concurrency-remove";

const BARE: &str =
    "type = \"acacia.audio.audiomixersettings\"\nfuture_key = \"kept\"\n\n[[buses]]\nname = \"Music\"\nid = 1\n";
const EVENT_PATH: &str = "assets/audio/step.acaciadata";
const EVENT: &str = "type = \"acacia.audio.audioevent\"\nname = \"step\"\nbus = \"Master\"\nconcurrency = [\"Steps\"]\npriority = 128\nmax_instances = 2\nstealing = \"none\"\n\n[instrument]\ntype = \"single\"\nclip = \"project://assets/step.wav\"\n";

const NONE: &str = "No concurrency groups.";
const SHOWN: &str = "Steps: at most 2, stop_oldest, per owner, retrigger 0.25 s, steal fade 0.5 s s_curve, ducks by 0.5 on priority, attack 0.125 s, recovery 0.75 s";
fn settings() -> AudioConcurrencySettings {
    AudioConcurrencySettings::default()
        .with_max_count(2)
        .with_rule(AudioConcurrencyRule::StopOldest)
        .with_limit_to_owner(true)
        .with_retrigger_seconds(0.25)
        .with_steal_fade(AudioFade::new(0.5, CurveShape::SCurve))
        .with_ducking(
            AudioConcurrencyDucking::default()
                .with_volume_scale(0.5)
                .with_mode(AudioDuckingMode::Priority)
                .with_attack_seconds(0.125)
                .with_recovery_seconds(0.75)
                .with_can_recover(true),
        )
}

fn concurrency_page() -> Documents {
    let write = move |session: &mut acacia_editor::session::EditorSession| {
        let path = std::path::Path::new(session.project_path()).join(MIXER_PATH);
        std::fs::write(path, BARE).unwrap();
        let (result, _) = session.write_asset_bytes(EVENT_PATH, EVENT.as_bytes(), "Add step");
        assert!(result.is_success(), "{result:?}");
    };
    let mut editor = Documents::package_window(MIXER_WINDOW, write);
    editor.open_panel(GROUPS);
    editor
}

fn on_disk(editor: &Documents) -> Vec<(String, AudioConcurrencySettings)> {
    load_mixer(&editor.disk(MIXER_PATH))
        .unwrap()
        .concurrency
        .into_iter()
        .map(|group| (group.name, group.settings))
        .collect()
}

fn type_group(editor: &mut Documents) {
    for (id, text) in [
        (NAME, "Steps"),
        (MAX_COUNT, "2"),
        (RULE, "stop_oldest"),
        (OWNER, "true"),
        (RETRIGGER, "0.25"),
        (FADE, "0.5"),
        (SHAPE, "s_curve"),
        (DUCK_SCALE, "0.5"),
        (DUCK_MODE, "priority"),
        (DUCK_ATTACK, "0.125"),
        (DUCK_RECOVERY, "0.75"),
        (DUCK_RECOVERS, "true"),
    ] {
        editor.type_into(id, text);
    }
}

#[test]
fn a_group_writes_undoes_and_reads_back_from_the_file() {
    let _turn = managed_session_turn();
    let mut editor = concurrency_page();
    editor.settle("nothing is declared", |editor| editor.shown(GROUPS) == NONE);

    type_group(&mut editor);
    editor.click(SET);
    editor.settle("the group shows", |editor| editor.shown(GROUPS) == SHOWN);
    assert_eq!(on_disk(&editor), vec![("Steps".to_string(), settings())]);
    let written = editor.disk(MIXER_PATH);
    assert!(written.contains("future_key = \"kept\""), "{written}");

    // One edit, however many values it took: one undo takes the whole group.
    editor.click(UNDO);
    editor.settle("the group is undone", |editor| editor.shown(GROUPS) == NONE);
    assert_eq!(on_disk(&editor), Vec::new());
    editor.click(REDO);
    editor.settle("the group is back", |editor| editor.shown(GROUPS) == SHOWN);
    assert_eq!(editor.disk(MIXER_PATH), written);

    // What the runtime or the page refuses never reaches the file.
    editor.type_into(RULE, "sudden");
    editor.click(SET);
    editor.settle("the rule is refused", |editor| {
        editor.shown(DIAGNOSTICS).contains("'sudden' is not a concurrency rule")
    });
    assert_eq!(editor.disk(MIXER_PATH), written);
    editor.type_into(RULE, "stop_oldest");
    editor.type_into(DUCK_SCALE, "2");
    editor.click(SET);
    editor.settle("the scale is refused", |editor| {
        editor.shown(DIAGNOSTICS).contains("ducking needs gain")
    });
    assert_eq!(editor.disk(MIXER_PATH), written);
    editor.type_into(DUCK_SCALE, "0.5");

    // A field left blank keeps what the file holds.
    editor.type_into(MAX_COUNT, "4");
    editor.type_into(RETRIGGER, "");
    editor.click(SET);
    editor.settle("the count moves", |editor| editor.shown(GROUPS).contains("at most 4"));
    let expected = settings().with_max_count(4);
    assert_eq!(on_disk(&editor), vec![("Steps".to_string(), expected)]);

    editor.click(REMOVE);
    editor.settle("the group is removed", |editor| editor.shown(GROUPS) == NONE);
    assert_eq!(on_disk(&editor), Vec::new());
    assert!(editor.disk(MIXER_PATH).contains("future_key = \"kept\""));
}

#[test]
fn settings_and_events_that_conflict_show() {
    let _turn = managed_session_turn();
    let mut editor = concurrency_page();
    editor.settle("the event joins a group with no settings", |editor| {
        editor
            .shown(PROBLEMS)
            .contains("step.acaciadata: 'Steps' has no settings")
    });

    editor.type_into(NAME, "Steps");
    editor.type_into(MAX_COUNT, "1");
    editor.type_into(DUCK_SCALE, "0.5");
    editor.type_into(FADE, "0.5");
    editor.click(SET);
    editor.settle("the conflicts show", |editor| {
        let shown = editor.shown(PROBLEMS);
        shown.contains("nothing to duck")
            && shown.contains("its steal fade never runs")
            && shown.contains("A limit of 2 cannot be reached in 'Steps'")
            && !shown.contains("has no settings")
    });

    editor.type_into(MAX_COUNT, "2");
    editor.type_into(RULE, "stop_oldest");
    editor.click(SET);
    editor.settle("settings that agree say nothing", |editor| {
        editor.shown(PROBLEMS).is_empty()
    });
}
