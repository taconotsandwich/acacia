//! The task nodes the tests put in their graphs, by the ids a saved graph
//! names them with.

#![allow(dead_code, reason = "the unit tests and the integration tests each use a part of it")]

use acacia_core::AssetId;

use super::fixture::{Task, Value};

/// The rig's playback channel.
pub(super) const CHANNEL: u32 = 10;

pub(super) const STOP_PLAYBACK: &str = "acacia.animation.stop-playback";
pub(super) const WAIT_FOR_PLAYBACK: &str = "acacia.animation.wait-for-playback";
pub(super) const OBSERVE_FINISHED: &str = "acacia.animation2d.observe-finished";
pub(super) const OBSERVE_FRAME: &str = "acacia.animation2d.observe-frame";
pub(super) const PLAY_SPRITE_CLIP: &str = "acacia.animation2d.play-sprite-clip";
pub(super) const PLAY_TRACK_CLIP: &str = "acacia.animation2d.play-track-clip";
pub(super) const OBSERVE_MONTAGE_SLOT_2D: &str = "acacia.animation2d.observe-montage-slot";
pub(super) const OBSERVE_TAG_2D: &str = "acacia.animation2d.observe-tag";
pub(super) const PLAY_MONTAGE_2D: &str = "acacia.animation2d.play-montage";
pub(super) const PLAY_STATE_2D: &str = "acacia.animation2d.play-state";
pub(super) const QUEUE_STATE_2D: &str = "acacia.animation2d.queue-state";
pub(super) const SET_BOOL_2D: &str = "acacia.animation2d.set-bool";
pub(super) const SET_INT_2D: &str = "acacia.animation2d.set-int";
pub(super) const SET_FLOAT_2D: &str = "acacia.animation2d.set-float";
pub(super) const FIRE_TRIGGER_2D: &str = "acacia.animation2d.fire-trigger";
pub(super) const OBSERVE_MONTAGE_SLOT: &str = "acacia.animation3d.observe-montage-slot";
pub(super) const OBSERVE_TAG: &str = "acacia.animation3d.observe-tag";
pub(super) const PLAY_MONTAGE: &str = "acacia.animation3d.play-montage";
pub(super) const PLAY_STATE: &str = "acacia.animation3d.play-state";
pub(super) const QUEUE_STATE: &str = "acacia.animation3d.queue-state";
pub(super) const SET_BOOL: &str = "acacia.animation3d.set-bool";
pub(super) const SET_INT: &str = "acacia.animation3d.set-int";
pub(super) const SET_FLOAT: &str = "acacia.animation3d.set-float";
pub(super) const SET_VECTOR3: &str = "acacia.animation3d.set-vector3";
pub(super) const FIRE_TRIGGER: &str = "acacia.animation3d.fire-trigger";

pub(super) fn play_sprite(clip: AssetId, key: u32) -> Task {
    Task::new(PLAY_SPRITE_CLIP)
        .with("Clip", Value::Asset(clip))
        .with("Playback", Value::Id(key))
}

pub(super) fn observe_finished() -> Task {
    Task::new(OBSERVE_FINISHED)
}

/// Waits for the frame unless told to check it.
pub(super) fn observe_frame(frame: i32) -> Task {
    Task::new(OBSERVE_FRAME)
        .with("Frame", Value::Int(frame))
        .with("Mode", Value::Choice("Wait"))
}

pub(super) fn wait(key: u32) -> Task {
    Task::new(WAIT_FOR_PLAYBACK).with("Playback", Value::Id(key))
}

pub(super) fn stop(key: u32) -> Task {
    Task::new(STOP_PLAYBACK).with("Playback", Value::Id(key))
}

pub(super) fn play_state(state: u32, key: u32) -> Task {
    Task::new(PLAY_STATE)
        .with("Channel", Value::Id(CHANNEL))
        .with("State", Value::Id(state))
        .with("Playback", Value::Id(key))
}

pub(super) fn queue_state(key: u32, state: u32) -> Task {
    Task::new(QUEUE_STATE)
        .with("Playback", Value::Id(key))
        .with("Channel", Value::Id(CHANNEL))
        .with("State", Value::Id(state))
}

pub(super) fn play_montage(montage: AssetId, key: u32) -> Task {
    Task::new(PLAY_MONTAGE)
        .with("Montage", Value::Asset(montage))
        .with("Playback", Value::Id(key))
}

pub(super) fn observe_tag(tag: &str) -> Task {
    Task::new(OBSERVE_TAG).with("Tag", Value::Text(tag.to_string()))
}

pub(super) fn observe_slot(slot: &str) -> Task {
    Task::new(OBSERVE_MONTAGE_SLOT).with("Slot", Value::Text(slot.to_string()))
}

pub(super) fn parameter(id: &'static str, name: &str) -> Task {
    Task::new(id).with("Parameter", Value::Text(name.to_string()))
}

pub(super) fn set_float(name: &str, value: f32) -> Task {
    parameter(SET_FLOAT, name).with("Value", Value::Float(value))
}

pub(super) fn set_bool(name: &str, value: bool) -> Task {
    parameter(SET_BOOL, name).with("Value", Value::Bool(value))
}

pub(super) fn set_int(name: &str, value: i32) -> Task {
    parameter(SET_INT, name).with("Value", Value::Int(value))
}

pub(super) fn set_vector3(name: &str, x: f32, y: f32, z: f32) -> Task {
    parameter(SET_VECTOR3, name)
        .with("X", Value::Float(x))
        .with("Y", Value::Float(y))
        .with("Z", Value::Float(z))
}

pub(super) fn fire_trigger(name: &str) -> Task {
    parameter(FIRE_TRIGGER, name)
}
