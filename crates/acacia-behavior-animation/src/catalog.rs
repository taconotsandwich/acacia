//! What the editor's palette shows of each animation task: its name,
//! category and tooltip, the enum types its choice keys use, where its
//! choices come from, and what it claims while it runs.

#[cfg(feature = "animation3d")]
use acacia_behavior::authoring::BehaviorTaskChoices;
use acacia_behavior::authoring::BehaviorTaskClaim;
use acacia_behavior::engine::NativeTaskType;

#[cfg(feature = "animation3d")]
use crate::parameter::{FIRE_TRIGGER, SET_BOOL, SET_FLOAT, SET_INT, SET_VECTOR3};
use crate::playback::{STOP_PLAYBACK, WAIT_FOR_PLAYBACK};
#[cfg(feature = "animation3d")]
use crate::pose::{OBSERVE_MONTAGE_SLOT, OBSERVE_TAG, PLAY_MONTAGE, PLAY_STATE, QUEUE_STATE};
#[cfg(feature = "animation2d")]
use crate::skeletal2d::PLAY_TRACK_CLIP;
#[cfg(feature = "animation2d")]
use crate::sprite::{OBSERVE_FINISHED, OBSERVE_FRAME, PLAY_SPRITE_CLIP};

const CATEGORY: &str = "Animation";

const PLAYBACK_STOP: &str = "acacia.animation.PlaybackStop";
const PLAYBACK_WAIT_CONDITION: &str = "acacia.animation.PlaybackWaitCondition";
const OBSERVATION: &str = "acacia.animation.AnimationObservation";
const COMPLETION: &str = "acacia.animation.AnimationTaskCompletion";
#[cfg(feature = "animation2d")]
const LOOP_MODE: &str = "acacia.animation.LoopMode";
#[cfg(feature = "animation2d")]
const SPRITE_REPLACEMENT: &str = "acacia.animation2d.SpriteReplacement";
#[cfg(feature = "animation2d")]
const TRACK_MIX_BLEND: &str = "acacia.animation2d.TrackMixBlend";
#[cfg(feature = "animation3d")]
const SLOT_REPLACEMENT: &str = "acacia.animation3d.SlotReplacement";
#[cfg(feature = "animation3d")]
const RESTART: &str = "acacia.animation3d.AnimationRestart";
#[cfg(feature = "animation3d")]
const SYNC: &str = "acacia.animation3d.AnimationSync";
#[cfg(feature = "animation3d")]
const SCOPE: &str = "acacia.animation3d.PoseParameterScope";

/// The domain whose editor reads the pose tasks' choices from their assets.
#[cfg(feature = "animation3d")]
const POSE_CHOICES: &str = "acacia.animation3d";

/// Choices the pose editor reads from the assets the `from` fields hold.
#[cfg(feature = "animation3d")]
fn pose_choices(source: &str, from: &[&str], filter: Option<&str>, filter_from: Option<&str>) -> BehaviorTaskChoices {
    BehaviorTaskChoices {
        domain: POSE_CHOICES.to_string(),
        source: source.to_string(),
        from: from.iter().map(|field| field.to_string()).collect(),
        filter: filter.map(str::to_string),
        filter_from: filter_from.map(str::to_string),
    }
}

/// A claim the task holds while it waits for its playback to finish.
fn held_until_finished(group: &str, with: &[&str], zero_is_free: bool) -> BehaviorTaskClaim {
    BehaviorTaskClaim {
        group: group.to_string(),
        with: with.iter().map(|field| field.to_string()).collect(),
        held_while: Some("Completion".to_string()),
        held_value: Some("WhenFinished".to_string()),
        zero_is_free,
    }
}

/// The key a playing task holds; zero names no key.
fn playback_key() -> BehaviorTaskClaim {
    held_until_finished("playback-key", &[], true)
}

/// `declared` with what the editor shows of it.
pub(crate) fn listed(declared: NativeTaskType) -> NativeTaskType {
    let id = declared.id().to_string();
    match id.as_str() {
        STOP_PLAYBACK => {
            list(declared, "Stop Playback", "Stops the playback under a key.").with_enum_type("Stop", PLAYBACK_STOP)
        }
        WAIT_FOR_PLAYBACK => list(
            declared,
            "Wait For Playback",
            "Waits for the playback under a key to end.",
        )
        .with_enum_type("Until", PLAYBACK_WAIT_CONDITION),
        #[cfg(feature = "animation2d")]
        OBSERVE_FINISHED => list(
            declared,
            "Observe Sprite Finished",
            "Observes that a sprite animator just finished.",
        )
        .with_enum_type("Mode", OBSERVATION),
        #[cfg(feature = "animation2d")]
        OBSERVE_FRAME => list(
            declared,
            "Observe Sprite Frame",
            "Observes that a sprite animator shows a frame.",
        )
        .with_enum_type("Mode", OBSERVATION),
        #[cfg(feature = "animation2d")]
        PLAY_SPRITE_CLIP => list(declared, "Play Sprite Clip", "Plays a sprite clip on a SpriteAnimator.")
            .with_enum_type("Replacement", SPRITE_REPLACEMENT)
            .with_enum_type("Completion", COMPLETION)
            .with_claim("Target", held_until_finished("sprite-animator", &[], false))
            .with_claim("Playback", playback_key()),
        #[cfg(feature = "animation2d")]
        PLAY_TRACK_CLIP => list(
            declared,
            "Play 2D Track Clip",
            "Plays a 2D skeletal clip on an Animator2D track.",
        )
        .with_enum_type("LoopMode", LOOP_MODE)
        .with_enum_type("MixBlend", TRACK_MIX_BLEND)
        .with_enum_type("Completion", COMPLETION)
        .with_enum_type("OnExit", PLAYBACK_STOP)
        .with_claim("Track", held_until_finished("skeletal2d-track", &["Target"], false))
        .with_claim("Playback", playback_key()),
        #[cfg(feature = "animation3d")]
        SET_BOOL => set(
            list(declared, "Set Pose Bool", "Sets a bool parameter on an Animator3D."),
            "bool",
        ),
        #[cfg(feature = "animation3d")]
        SET_INT => set(
            list(declared, "Set Pose Int", "Sets an int parameter on an Animator3D."),
            "int",
        ),
        #[cfg(feature = "animation3d")]
        SET_FLOAT => set(
            list(declared, "Set Pose Float", "Sets a float parameter on an Animator3D."),
            "float",
        ),
        #[cfg(feature = "animation3d")]
        SET_VECTOR3 => set(
            list(
                declared,
                "Set Pose Vector3",
                "Sets a vector parameter on an Animator3D.",
            ),
            "vector3",
        ),
        #[cfg(feature = "animation3d")]
        FIRE_TRIGGER => list(
            declared,
            "Fire Pose Trigger",
            "Fires a trigger parameter on an Animator3D.",
        )
        .with_choices(
            "Parameter",
            pose_choices("parameters", &["Graph"], Some("trigger"), None),
        ),
        #[cfg(feature = "animation3d")]
        OBSERVE_MONTAGE_SLOT => list(
            declared,
            "Observe Montage Slot",
            "Observes that a montage holds a slot.",
        )
        .with_enum_type("Mode", OBSERVATION)
        .with_choices("Slot", pose_choices("slots", &["Graph", "Montage"], None, None)),
        #[cfg(feature = "animation3d")]
        OBSERVE_TAG => list(declared, "Observe Pose Tag", "Observes that a pose tag is active.")
            .with_enum_type("Mode", OBSERVATION)
            .with_choices("Tag", pose_choices("tags", &["Graph", "Montage"], None, None)),
        #[cfg(feature = "animation3d")]
        PLAY_MONTAGE => list(declared, "Play Montage", "Plays a montage on an Animator3D.")
            .with_enum_type("Replacement", SLOT_REPLACEMENT)
            .with_enum_type("Completion", COMPLETION)
            .with_enum_type("OnExit", PLAYBACK_STOP)
            .with_claim("Montage", held_until_finished("montage", &["Target"], false))
            .with_claim("Playback", playback_key()),
        #[cfg(feature = "animation3d")]
        PLAY_STATE => state(list(
            declared,
            "Play Pose State",
            "Plays a pose state on an Animator3D.",
        ))
        .with_enum_type("Restart", RESTART)
        .with_claim("Channel", held_until_finished("pose-channel", &["Target"], false)),
        #[cfg(feature = "animation3d")]
        QUEUE_STATE => state(list(
            declared,
            "Queue Pose State",
            "Queues a pose state after the one under a key.",
        )),
        _ => declared,
    }
}

/// `declared` under `name` in the animation category, with `tooltip`.
fn list(declared: NativeTaskType, name: &str, tooltip: &str) -> NativeTaskType {
    declared.with_name(name).with_category(CATEGORY).with_tooltip(tooltip)
}

/// A set task's listing: its scope, and the parameters of `kind` its
/// graph offers.
#[cfg(feature = "animation3d")]
fn set(declared: NativeTaskType, kind: &str) -> NativeTaskType {
    declared
        .with_enum_type("Scope", SCOPE)
        .with_choices("Parameter", pose_choices("parameters", &["Graph"], Some(kind), None))
}

/// A state task's listing: the channels and states its graph offers, and
/// how it plays and ends.
#[cfg(feature = "animation3d")]
fn state(declared: NativeTaskType) -> NativeTaskType {
    declared
        .with_enum_type("Sync", SYNC)
        .with_enum_type("Completion", COMPLETION)
        .with_enum_type("OnExit", PLAYBACK_STOP)
        .with_choices("Channel", pose_choices("channels", &["Graph"], None, None))
        .with_choices("State", pose_choices("states", &["Graph"], None, Some("Channel")))
        .with_claim("Playback", playback_key())
}
