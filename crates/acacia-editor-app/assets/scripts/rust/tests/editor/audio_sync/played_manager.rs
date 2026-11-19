//! What the Game Syncs window changed across documents, played from the files it
//! saved: a game reaches each by the name and scope the window gave it.

use acacia_audio_editor::audio::{AudioEventId, AudioOwnerId, AudioStateGroup, Fade, Quantization};
use acacia_audio_editor::document::parse_valid;

use super::game_syncs::{LIST, NAME, SCOPE, SET_SCOPE, STATUS, file, open, rename};
use super::*;
use crate::audio_authoring::audio_event::stage::{Stage, assert_level};

const STEP: &str = "project://assets/step.wav";
const NEAR_PATH: &str = "assets/audio/near.acaciadata";
const FAR_PATH: &str = "assets/audio/far.acaciadata";
const GROUND_PATH: &str = "assets/audio/ground.acaciadata";
const COMBAT_PATH: &str = "assets/audio/combat.acaciadata";
const NEAR_REFERENCE: &str = "project://assets/audio/near.acaciadata";
const FAR_REFERENCE: &str = "project://assets/audio/far.acaciadata";
const NEAR_LEVEL: f32 = 0.25;
const FAR_LEVEL: f32 = 0.5;

/// A sound whose volume follows the global `speed`, which starts at a half.
fn swell(name: &str) -> String {
    format!(
        r#"type = "acacia.audio.audioevent"
name = "{name}"
bus = "Master"
priority = 128
max_instances = 4
stealing = "none"

[instrument]
type = "single"
clip = "{STEP}"

[[parameters]]
name = "speed"
flags = "GLOBAL"
kind = {{ type = "continuous", min = 0.0, max = 1.0, default = 0.5 }}

[[automation]]
parameter = "speed"
target = "volume"
points = [[0.0, 0.0], [1.0, 1.0]]
"#
    )
}

/// A switch on `surface` over the two sounds.
fn ground() -> String {
    format!(
        r#"type = "acacia.audio.audioevent"
name = "ground"
bus = "Master"
priority = 128
max_instances = 4
stealing = "none"

[instrument]
type = "switch"
parameter = "surface"

[[instrument.cases]]
label = "grass"
event = "{NEAR_REFERENCE}"

[[instrument.cases]]
label = "wood"
event = "{FAR_REFERENCE}"

[[parameters]]
name = "surface"
kind = {{ type = "labeled", labels = ["grass", "wood"], default = 0 }}
"#
    )
}

/// The two sounds as their own events in a bank of this stage, under `near` and
/// `far`, played from the text given.
fn sounds(stage: &mut Stage, near: &str, far: &str) -> (String, String) {
    let near_clip = stage.tone_clip("near-tone", NEAR_LEVEL);
    let far_clip = stage.tone_clip("far-tone", FAR_LEVEL);
    (near.replace(STEP, &near_clip), far.replace(STEP, &far_clip))
}

fn start_as(stage: &mut Stage, text: &str, owner: AudioOwnerId, voices: usize) -> AudioEventId {
    let id = stage.create(text);
    stage.events().set_audio_owner(id, owner).unwrap();
    stage.events().start(id, Quantization::Immediate).unwrap();
    stage.settle_voices(voices);
    id
}

#[test]
fn a_renamed_game_sync_is_reached_by_its_new_name_in_every_document() {
    let _turn = managed_session_turn();
    let mut manager = open(vec![
        (NEAR_PATH, swell("near")),
        (FAR_PATH, swell("far")),
        (GROUND_PATH, ground()),
    ]);
    manager.settle_shown(LIST, "rtpc speed (global), 4 uses");
    rename(&mut manager, "speed", "", "pace");
    manager.settle_shown(STATUS, "Renamed 'speed' to 'pace' in 2 documents.");
    manager.settle_shown(LIST, "rtpc pace (global), 4 uses");
    rename(&mut manager, "surface", "grass", "moss");
    manager.settle_shown(STATUS, "Renamed 'grass' to 'moss' in 1 document.");
    manager.settle_shown(LIST, "switch surface (instance): moss, wood, 2 uses");
    rename(&mut manager, "surface", "", "footing");
    manager.settle_shown(STATUS, "Renamed 'surface' to 'footing' in 1 document.");
    manager.settle_shown(LIST, "switch footing (instance): moss, wood, 2 uses");
    rename(&mut manager, "combat", "calm", "peace");
    manager.settle_shown(STATUS, "Renamed 'calm' to 'peace' in 1 document.");
    let near = file(&manager, NEAR_PATH);
    let far = file(&manager, FAR_PATH);
    let ground = file(&manager, GROUND_PATH);
    let combat = file(&manager, COMBAT_PATH);
    manager.stop();

    // The parameter, through both documents that use it.
    let mut stage = Stage::new();
    let (near, far) = sounds(&mut stage, &near, &far);
    let near_id = stage.start(&near, 1);
    let far_id = stage.start(&far, 2);
    let both = NEAR_LEVEL + FAR_LEVEL;
    assert_level(stage.rest(2_048), both * 0.5, "the default, shared");
    stage.events().set_global_parameter("pace", 1.0).unwrap();
    assert_level(stage.rest(2_048), both, "the new name reaches both");
    assert!(stage.events().set_global_parameter("speed", 0.0).is_err());
    assert_level(stage.rest(2_048), both, "the old name reaches nothing");
    for id in [near_id, far_id] {
        stage.events().stop(id, Fade::NONE).unwrap();
    }
    stage.rest(1_024);
    stage.settle_voices(0);

    // The switch, by its new name and label, still on the case the label named.
    let near_event = stage.event("near", &near);
    let far_event = stage.event("far", &far);
    let playable = ground
        .replace(NEAR_REFERENCE, &near_event)
        .replace(FAR_REFERENCE, &far_event);
    let id = stage.start(&playable, 1);
    assert_level(
        stage.rest(2_048),
        NEAR_LEVEL,
        "the renamed label holds its case",
    );
    assert_eq!(stage.events().parameter_label(id, "footing"), Some("moss"));
    assert!(
        stage
            .events()
            .set_parameter_label(id, "footing", "grass")
            .is_err()
    );
    assert!(
        stage
            .events()
            .set_parameter_label(id, "surface", "wood")
            .is_err()
    );
    stage
        .events()
        .set_parameter_label(id, "footing", "wood")
        .unwrap();
    stage.rest(2_048);
    assert_level(stage.rest(2_048), FAR_LEVEL, "the other label");
    stage
        .events()
        .set_parameter_label(id, "footing", "moss")
        .unwrap();
    stage.rest(2_048);
    assert_level(stage.rest(2_048), NEAR_LEVEL, "back on the renamed label");

    // The state group, by the state's new name and from its new default.
    let group: AudioStateGroup = parse_valid(&combat, AudioStateGroup::validate).unwrap();
    assert_eq!(group.default_state, "peace");
    stage.events().register_audio_state_group(group).unwrap();
    assert_eq!(stage.events().audio_state("combat"), Some("peace"));
    assert!(stage.events().set_audio_state("combat", "calm").is_err());
    stage.events().set_audio_state("combat", "peace").unwrap();
}

#[test]
fn a_scope_chosen_in_the_window_gives_each_owner_its_own_value() {
    let _turn = managed_session_turn();
    let mut manager = open(vec![(NEAR_PATH, swell("near")), (FAR_PATH, swell("far"))]);
    manager.settle_shown(LIST, "rtpc speed (global), 4 uses");
    manager.type_into(NAME, "speed");
    manager.type_into(SCOPE, "owner");
    manager.click(SET_SCOPE);
    manager.settle_shown(STATUS, "'speed' is owner: changed 2 documents.");
    let near = file(&manager, NEAR_PATH);
    let far = file(&manager, FAR_PATH);
    manager.stop();

    let mut stage = Stage::new();
    let (near, far) = sounds(&mut stage, &near, &far);
    let one = stage.events().register_audio_owner().unwrap();
    let two = stage.events().register_audio_owner().unwrap();
    start_as(&mut stage, &near, one, 1);
    start_as(&mut stage, &far, two, 2);
    let both = NEAR_LEVEL + FAR_LEVEL;
    assert_level(stage.rest(2_048), both * 0.5, "each owner at the default");

    stage
        .events()
        .set_owner_parameter(one, "speed", 1.0)
        .unwrap();
    assert_level(
        stage.rest(2_048),
        NEAR_LEVEL + FAR_LEVEL * 0.5,
        "the first owner moved",
    );
    stage
        .events()
        .set_owner_parameter(two, "speed", 0.0)
        .unwrap();
    assert_level(stage.rest(2_048), NEAR_LEVEL, "the second owner moved");

    // The shared value is only what an instance with no owner falls back on.
    stage.events().set_global_parameter("speed", 1.0).unwrap();
    assert_level(stage.rest(2_048), NEAR_LEVEL, "the owners keep their own");
}
