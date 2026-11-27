//! The state group page played from the files saved: each state holds the snapshot
//! it was given, the table says how long the mix takes to get there, and the names
//! the page gave are the ones a game uses.

use acacia_audio::{AudioStateGroup, AudioStateGroupInspection};
use acacia_audio_session_editor::catalog::load_mixer;
use acacia_audio_session_editor::document::parse_valid;

use super::MIXER_PATH;
use super::state_group::{
    GROUP, GROUP_PATH, MAKE_DEFAULT, MAP, RENAME, RENAME_TO, SECONDS, SET_DEFAULT_FADE, SHAPE,
    SNAPSHOT, SNAPSHOT_PATH, STATE, STATES, TRANSITIONS, add_state, group_page, set_transition,
};
use crate::audio_authoring::audio_event::stage::{
    Stage, assert_follows, assert_holds, assert_level,
};
use crate::audio_documents::Documents;
use crate::managed_session_turn;

const COMBAT: &str = "combat";
const UNDERWATER: &str = "project://assets/audio/underwater.acaciadata";
/// What the fixture's snapshot does to the Music bus.
const UNDERWATER_DB: f32 = -12.0;
const LEVEL: f32 = 0.5;

/// `LEVEL` with its bus at this many decibels.
fn at(db: f32) -> f32 {
    LEVEL * 10f32.powf(db / 20.0)
}

struct Saved {
    group: String,
    snapshot: String,
    mixer: String,
}

impl Saved {
    fn of(editor: Documents) -> Self {
        let saved = Self {
            group: editor.disk(GROUP_PATH),
            snapshot: editor.disk(SNAPSHOT_PATH),
            mixer: editor.disk(MIXER_PATH),
        };
        editor.stop();
        saved
    }

    /// An engine with the saved mixer, the saved group registered, and a sound on
    /// the bus the group's snapshot moves.
    fn play(&self) -> Stage {
        let mut stage = Stage::with(load_mixer(&self.mixer).unwrap());
        let snapshot = stage.snapshot("underwater", &self.snapshot);
        let text = self.group.replace(UNDERWATER, &snapshot);
        let group: AudioStateGroup = parse_valid(&text, AudioStateGroup::validate).unwrap();
        stage.events().register_audio_state_group(group).unwrap();
        let clip = stage.tone_clip("music", LEVEL);
        let music = format!(
            r#"type = "acacia.audio.audioevent"
name = "music"
bus = "Music"
priority = 128
max_instances = 4
stealing = "none"

[instrument]
type = "single"
clip = "{clip}"
"#
        );
        stage.start(&music, 1);
        stage
    }
}

fn map_to_underwater(editor: &mut Documents, state: &str) {
    editor.type_into(STATE, state);
    editor.type_into(SNAPSHOT, SNAPSHOT_PATH);
    editor.click(MAP);
    let shown = format!("{state}: holds {UNDERWATER}");
    editor.settle("the map shows", |editor| {
        editor.shown(STATES).contains(&shown)
    });
}

fn inspected(stage: &mut Stage) -> AudioStateGroupInspection {
    stage
        .events()
        .audio_state_group_inspection()
        .into_iter()
        .find(|group| group.name == COMBAT)
        .unwrap()
}

/// Run frames with no time passing until the mix follows `state`.
#[track_caller]
fn settle_state(stage: &mut Stage, state: &str) {
    let followed = (0..1000).any(|_| {
        stage.app.update();
        std::thread::sleep(std::time::Duration::from_millis(1));
        inspected(stage).applied_state.as_deref() == Some(state)
    });
    assert!(followed, "wanted {state}, have {:?}", inspected(stage));
}

fn go_to(stage: &mut Stage, state: &str) {
    stage.events().set_audio_state(COMBAT, state).unwrap();
    settle_state(stage, state);
}

#[track_caller]
fn assert_holds_snapshot(stage: &mut Stage, snapshot: Option<&str>) {
    let group = inspected(stage);
    assert_eq!(group.snapshot.as_deref(), snapshot, "{group:?}");
    assert_eq!(group.error, None, "{group:?}");
}

#[test]
fn a_saved_state_moves_the_mix_along_the_transition_the_page_shows() {
    const TO_TENSE: usize = 4_800;
    const TO_CALM: usize = 9_600;
    const DEFAULT_FADE: usize = 2_400;
    let _turn = managed_session_turn();
    let mut editor = group_page(GROUP);
    map_to_underwater(&mut editor, "alert");
    set_transition(&mut editor, "calm", "alert", "0.1", "linear");
    set_transition(&mut editor, "alert", "calm", "0.2", "linear");
    editor.type_into(SECONDS, "0.05");
    editor.type_into(SHAPE, "");
    editor.click(SET_DEFAULT_FADE);
    editor.settle("the default fade shows", |editor| {
        editor.shown(TRANSITIONS).contains("Default: 0.05 s linear")
    });
    add_state(&mut editor, "quiet");
    editor.type_into(STATE, "alert");
    editor.type_into(RENAME_TO, "tense");
    editor.click(RENAME);
    editor.settle("the rename reaches the table", |editor| {
        editor
            .shown(TRANSITIONS)
            .contains("calm to tense: 0.1 s linear")
    });
    let saved = Saved::of(editor);

    let mut stage = saved.play();
    settle_state(&mut stage, "calm");
    assert_level(stage.rest(1_024), LEVEL, "calm holds nothing");
    assert_holds_snapshot(&mut stage, None);
    assert!(stage.events().set_audio_state(COMBAT, "alert").is_err());

    // Into the state, along the table's time, linear in decibels.
    go_to(&mut stage, "tense");
    let heard = stage.play(TO_TENSE + 1_024);
    assert_follows(&heard, 0, TO_TENSE, |frame| {
        at(UNDERWATER_DB * frame as f32 / TO_TENSE as f32)
    });
    let down = at(UNDERWATER_DB);
    assert_holds(
        &heard,
        TO_TENSE + 256..TO_TENSE + 1_024,
        down,
        "the snapshot",
    );
    assert_holds_snapshot(&mut stage, Some("underwater"));

    // Back out, along the other direction's time.
    go_to(&mut stage, "calm");
    let heard = stage.play(TO_CALM + 1_024);
    assert_follows(&heard, 0, TO_CALM, |frame| {
        at(UNDERWATER_DB * (1.0 - frame as f32 / TO_CALM as f32))
    });
    assert_holds(&heard, TO_CALM + 256..TO_CALM + 1_024, LEVEL, "released");
    assert_holds_snapshot(&mut stage, None);

    // What the table does not name takes the default fade.
    go_to(&mut stage, "tense");
    stage.rest(TO_TENSE + 1_024);
    go_to(&mut stage, "quiet");
    let heard = stage.play(DEFAULT_FADE + 1_024);
    assert_follows(&heard, 0, DEFAULT_FADE, |frame| {
        at(UNDERWATER_DB * (1.0 - frame as f32 / DEFAULT_FADE as f32))
    });
    assert_holds(
        &heard,
        DEFAULT_FADE + 256..DEFAULT_FADE + 1_024,
        LEVEL,
        "the default fade is over",
    );
}

#[test]
fn a_saved_default_state_holds_its_snapshot_from_the_first_sample() {
    let _turn = managed_session_turn();
    let mut editor = group_page(GROUP);
    map_to_underwater(&mut editor, "alert");
    editor.type_into(STATE, "alert");
    editor.click(MAKE_DEFAULT);
    editor.settle("the default moves", |editor| {
        editor.shown(STATES).contains("alert (default)")
    });
    let saved = Saved::of(editor);

    let mut stage = saved.play();
    settle_state(&mut stage, "alert");
    let heard = stage.play(1_024);
    assert_holds(
        &heard,
        64..1_024,
        at(UNDERWATER_DB),
        "no fade into the first",
    );
    assert_holds_snapshot(&mut stage, Some("underwater"));
}
