//! The ids saved graphs name the tasks by.

#[cfg(feature = "animation3d")]
use crate::parameter::{FIRE_TRIGGER, SET_BOOL, SET_FLOAT, SET_INT, SET_VECTOR3};
#[cfg(feature = "animation2d")]
use crate::parameter2d::{FIRE_TRIGGER_2D, SET_BOOL_2D, SET_FLOAT_2D, SET_INT_2D};
use crate::playback::{STOP_PLAYBACK, WAIT_FOR_PLAYBACK};
#[cfg(feature = "animation3d")]
use crate::pose::{OBSERVE_MONTAGE_SLOT, OBSERVE_TAG, PLAY_MONTAGE, PLAY_STATE, QUEUE_STATE};
#[cfg(feature = "animation2d")]
use crate::skeletal2d::PLAY_TRACK_CLIP;
#[cfg(feature = "animation2d")]
use crate::skeletal2d_graph::{
    OBSERVE_MONTAGE_SLOT_2D, OBSERVE_TAG_2D, PLAY_MONTAGE_2D, PLAY_STATE_2D, QUEUE_STATE_2D,
};
#[cfg(feature = "animation2d")]
use crate::sprite::{OBSERVE_FINISHED, OBSERVE_FRAME, PLAY_SPRITE_CLIP};

const SHARED: [&str; 2] = [STOP_PLAYBACK, WAIT_FOR_PLAYBACK];
#[cfg(feature = "animation2d")]
const ANIMATION_2D: [&str; 13] = [
    OBSERVE_FINISHED,
    OBSERVE_FRAME,
    PLAY_SPRITE_CLIP,
    PLAY_TRACK_CLIP,
    OBSERVE_MONTAGE_SLOT_2D,
    OBSERVE_TAG_2D,
    PLAY_MONTAGE_2D,
    PLAY_STATE_2D,
    QUEUE_STATE_2D,
    SET_BOOL_2D,
    SET_INT_2D,
    SET_FLOAT_2D,
    FIRE_TRIGGER_2D,
];
#[cfg(feature = "animation3d")]
const POSE: [&str; 10] = [
    OBSERVE_MONTAGE_SLOT,
    OBSERVE_TAG,
    PLAY_MONTAGE,
    PLAY_STATE,
    QUEUE_STATE,
    SET_BOOL,
    SET_INT,
    SET_FLOAT,
    SET_VECTOR3,
    FIRE_TRIGGER,
];

#[test]
fn the_shared_task_ids_are_stable() {
    assert_eq!(
        SHARED,
        ["acacia.animation.stop-playback", "acacia.animation.wait-for-playback"]
    );
}

#[cfg(feature = "animation2d")]
#[test]
fn the_sprite_task_ids_are_stable() {
    assert_eq!(
        ANIMATION_2D,
        [
            "acacia.animation2d.observe-finished",
            "acacia.animation2d.observe-frame",
            "acacia.animation2d.play-sprite-clip",
            "acacia.animation2d.play-track-clip",
            "acacia.animation2d.observe-montage-slot",
            "acacia.animation2d.observe-tag",
            "acacia.animation2d.play-montage",
            "acacia.animation2d.play-state",
            "acacia.animation2d.queue-state",
            "acacia.animation2d.set-bool",
            "acacia.animation2d.set-int",
            "acacia.animation2d.set-float",
            "acacia.animation2d.fire-trigger",
        ]
    );
}

#[cfg(feature = "animation3d")]
#[test]
fn the_pose_task_ids_are_stable() {
    assert_eq!(
        POSE,
        [
            "acacia.animation3d.observe-montage-slot",
            "acacia.animation3d.observe-tag",
            "acacia.animation3d.play-montage",
            "acacia.animation3d.play-state",
            "acacia.animation3d.queue-state",
            "acacia.animation3d.set-bool",
            "acacia.animation3d.set-int",
            "acacia.animation3d.set-float",
            "acacia.animation3d.set-vector3",
            "acacia.animation3d.fire-trigger",
        ]
    );
}
