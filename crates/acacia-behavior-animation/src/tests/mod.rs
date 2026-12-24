//! The animation tasks through the behavior runtime: graphs of task nodes,
//! bound against the types `BehaviorAnimationPlugin` registers, run on a
//! scene whose animators run the animation runtime's systems.

mod assets;
mod binding;
#[cfg(all(feature = "graph-authoring", feature = "animation2d", feature = "animation3d"))]
mod catalog;
mod fixture;
#[cfg(feature = "animation3d")]
mod parameter;
#[cfg(feature = "animation2d")]
mod playback;
#[cfg(feature = "animation3d")]
mod pose;
#[cfg(feature = "animation3d")]
mod pose_scene;
#[cfg(feature = "animation2d")]
mod sprite;
#[cfg(feature = "animation2d")]
mod sprite_clip;
#[cfg(feature = "animation2d")]
mod sprite_scene;

use acacia_core::AssetId;

#[cfg(feature = "animation3d")]
use crate::parameter::{FIRE_TRIGGER, SET_BOOL, SET_FLOAT, SET_INT, SET_VECTOR3};
use crate::playback::{STOP_PLAYBACK, WAIT_FOR_PLAYBACK};
#[cfg(feature = "animation3d")]
use crate::pose::{OBSERVE_MONTAGE_SLOT, OBSERVE_TAG, PLAY_MONTAGE, PLAY_STATE, QUEUE_STATE};
#[cfg(feature = "animation2d")]
use crate::sprite::{OBSERVE_FINISHED, OBSERVE_FRAME, PLAY_SPRITE_CLIP};
use fixture::{Task, Value};
#[cfg(feature = "animation3d")]
use pose_scene::CHANNEL;

#[cfg(feature = "animation2d")]
fn play_sprite(clip: AssetId, key: u32) -> Task {
    Task::new(PLAY_SPRITE_CLIP)
        .with("Clip", Value::Asset(clip))
        .with("Playback", Value::Id(key))
}

#[cfg(feature = "animation2d")]
fn observe_finished() -> Task {
    Task::new(OBSERVE_FINISHED)
}

#[cfg(feature = "animation2d")]
/// Waits for the frame unless told to check it.
fn observe_frame(frame: i32) -> Task {
    Task::new(OBSERVE_FRAME)
        .with("Frame", Value::Int(frame))
        .with("Mode", Value::Choice("Wait"))
}

fn wait(key: u32) -> Task {
    Task::new(WAIT_FOR_PLAYBACK).with("Playback", Value::Id(key))
}

fn stop(key: u32) -> Task {
    Task::new(STOP_PLAYBACK).with("Playback", Value::Id(key))
}

#[cfg(feature = "animation3d")]
fn play_state(state: u32, key: u32) -> Task {
    Task::new(PLAY_STATE)
        .with("Channel", Value::Id(CHANNEL))
        .with("State", Value::Id(state))
        .with("Playback", Value::Id(key))
}

#[cfg(feature = "animation3d")]
fn queue_state(key: u32, state: u32) -> Task {
    Task::new(QUEUE_STATE)
        .with("Playback", Value::Id(key))
        .with("Channel", Value::Id(CHANNEL))
        .with("State", Value::Id(state))
}

#[cfg(feature = "animation3d")]
fn play_montage(montage: AssetId, key: u32) -> Task {
    Task::new(PLAY_MONTAGE)
        .with("Montage", Value::Asset(montage))
        .with("Playback", Value::Id(key))
}

#[cfg(feature = "animation3d")]
fn observe_tag(tag: &str) -> Task {
    Task::new(OBSERVE_TAG).with("Tag", Value::Text(tag.to_string()))
}

#[cfg(feature = "animation3d")]
fn observe_slot(slot: &str) -> Task {
    Task::new(OBSERVE_MONTAGE_SLOT).with("Slot", Value::Text(slot.to_string()))
}

#[cfg(feature = "animation3d")]
fn parameter(id: &'static str, name: &str) -> Task {
    Task::new(id).with("Parameter", Value::Text(name.to_string()))
}

#[cfg(feature = "animation3d")]
fn set_float(name: &str, value: f32) -> Task {
    parameter(SET_FLOAT, name).with("Value", Value::Float(value))
}

#[cfg(feature = "animation3d")]
fn set_bool(name: &str, value: bool) -> Task {
    parameter(SET_BOOL, name).with("Value", Value::Bool(value))
}

#[cfg(feature = "animation3d")]
fn set_int(name: &str, value: i32) -> Task {
    parameter(SET_INT, name).with("Value", Value::Int(value))
}

#[cfg(feature = "animation3d")]
fn set_vector3(name: &str, x: f32, y: f32, z: f32) -> Task {
    parameter(SET_VECTOR3, name)
        .with("X", Value::Float(x))
        .with("Y", Value::Float(y))
        .with("Z", Value::Float(z))
}

#[cfg(feature = "animation3d")]
fn fire_trigger(name: &str) -> Task {
    parameter(FIRE_TRIGGER, name)
}
