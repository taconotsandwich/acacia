//! What the editor's palette lists of the animation tasks, through the
//! behavior catalog the editor builds.

use acacia_behavior::authoring::{BehaviorTaskCatalog, BehaviorTaskClaim, BehaviorTaskFieldKind, TaskCatalogEntry};

use crate::parameter::SET_FLOAT;
use crate::playback::{STOP_PLAYBACK, WAIT_FOR_PLAYBACK};
use crate::pose::{OBSERVE_TAG, PLAY_MONTAGE, PLAY_STATE, QUEUE_STATE};
use crate::sprite::{OBSERVE_FRAME, PLAY_SPRITE_CLIP};

fn catalog() -> BehaviorTaskCatalog {
    BehaviorTaskCatalog::absent().with_native_tasks(&crate::task_types(|_| true))
}

fn task(catalog: &BehaviorTaskCatalog, id: &str) -> TaskCatalogEntry {
    catalog.task(id).cloned().expect("the catalog lists the task")
}

/// The enum type and members of a choice field.
fn choice(entry: &TaskCatalogEntry, field: &str) -> (String, Vec<String>) {
    match &entry.field(field).expect("the task has the field").kind {
        BehaviorTaskFieldKind::Choice { enum_type, members } => (enum_type.clone(), members.clone()),
        kind => panic!("field '{field}' is {kind:?}"),
    }
}

fn members(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| name.to_string()).collect()
}

#[test]
fn every_task_type_is_listed_in_the_animation_category() {
    let catalog = catalog();

    assert!(catalog.problems().is_empty(), "{:?}", catalog.problems());
    assert_eq!(catalog.tasks().len(), crate::task_types(|_| true).len());
    for entry in catalog.tasks() {
        assert_eq!(entry.category.as_deref(), Some("Animation"), "{}", entry.id);
        assert!(entry.tooltip.is_some(), "{}", entry.id);
        assert_ne!(entry.name, entry.id);
    }
    assert_eq!(task(&catalog, PLAY_SPRITE_CLIP).name, "Play Sprite Clip");
    assert_eq!(task(&catalog, QUEUE_STATE).name, "Queue Pose State");
}

#[test]
fn choice_fields_take_their_enum_types_from_their_domain() {
    let catalog = catalog();

    assert_eq!(
        choice(&task(&catalog, STOP_PLAYBACK), "Stop"),
        (
            "acacia.animation.PlaybackStop".to_string(),
            members(&["BlendOut", "Immediate"])
        )
    );
    assert_eq!(
        choice(&task(&catalog, WAIT_FOR_PLAYBACK), "Until"),
        (
            "acacia.animation.PlaybackWaitCondition".to_string(),
            members(&["Completed", "Ended"])
        )
    );
    assert_eq!(
        choice(&task(&catalog, OBSERVE_FRAME), "Mode"),
        (
            "acacia.animation.AnimationObservation".to_string(),
            members(&["Check", "Wait"])
        )
    );
    let sprite = task(&catalog, PLAY_SPRITE_CLIP);
    assert_eq!(
        choice(&sprite, "Replacement"),
        (
            "acacia.animation2d.SpriteReplacement".to_string(),
            members(&["Interrupt", "Reject"])
        )
    );
    assert_eq!(
        choice(&sprite, "Completion"),
        (
            "acacia.animation.AnimationTaskCompletion".to_string(),
            members(&["WhenFinished", "WhenStarted"])
        )
    );
    let montage = task(&catalog, PLAY_MONTAGE);
    assert_eq!(choice(&montage, "Replacement").0, "acacia.animation3d.SlotReplacement");
    assert_eq!(choice(&montage, "OnExit").0, "acacia.animation.PlaybackStop");
    let state = task(&catalog, PLAY_STATE);
    assert_eq!(choice(&state, "Restart").0, "acacia.animation3d.AnimationRestart");
    assert_eq!(choice(&state, "Sync").0, "acacia.animation3d.AnimationSync");
    assert_eq!(
        choice(&task(&catalog, SET_FLOAT), "Scope"),
        (
            "acacia.animation3d.PoseParameterScope".to_string(),
            members(&["Persist", "WhileRunning"])
        )
    );
}

#[test]
fn pose_fields_read_their_choices_from_the_graph_and_montage() {
    let catalog = catalog();

    let parameter = task(&catalog, SET_FLOAT)
        .field("Parameter")
        .and_then(|field| field.choices.clone())
        .expect("a parameter lists the graph's");
    assert_eq!(parameter.domain, "acacia.animation3d");
    assert_eq!(parameter.from, ["Graph"]);
    assert_eq!(parameter.filter.as_deref(), Some("float"));

    let tag = task(&catalog, OBSERVE_TAG)
        .field("Tag")
        .and_then(|field| field.choices.clone())
        .expect("a tag lists the graph's and montage's");
    assert_eq!(tag.from, ["Graph", "Montage"]);

    let state = task(&catalog, PLAY_STATE)
        .field("State")
        .and_then(|field| field.choices.clone())
        .expect("a state lists its channel's");
    assert_eq!(state.from, ["Graph"]);
    assert_eq!(state.filter_from.as_deref(), Some("Channel"));
}

#[test]
fn a_playing_task_claims_its_key_and_its_animator_until_it_finishes() {
    let catalog = catalog();
    let claim = |id: &str, field: &str| -> BehaviorTaskClaim {
        task(&catalog, id)
            .field(field)
            .and_then(|field| field.claim.clone())
            .expect("the field claims")
    };

    let key = claim(PLAY_SPRITE_CLIP, "Playback");
    assert_eq!(key.group, "playback-key");
    assert!(key.zero_is_free);
    assert_eq!(key.held_while.as_deref(), Some("Completion"));
    assert_eq!(key.held_value.as_deref(), Some("WhenFinished"));
    assert_eq!(claim(PLAY_SPRITE_CLIP, "Target").group, "sprite-animator");

    let slot = claim(PLAY_MONTAGE, "Montage");
    assert_eq!(slot.group, "montage");
    assert_eq!(slot.with, ["Target"]);
    assert_eq!(claim(PLAY_STATE, "Channel").group, "pose-channel");
}
