//! Engine-internal API for `acacia-animation-core`.
//!
//! Exposes constructors, field accessors, parameter-override stack helpers,
//! checkpoint schedule hooks, and C ABI validation helpers without widening the
//! script-facing API in [`crate::script`].

use std::collections::HashMap;

use acacia_core::Entity;
use acacia_core::playback::PlaybackOwner;
use acacia_value::Value;
use glam::Vec3;

use crate::bone::BoneMask;
use crate::graph::{
    AnimationBool, AnimationFade, AnimationFloat, AnimationInt, AnimationParameterKind, AnimationParameterName,
    AnimationParameters, AnimationPlayError, AnimationRestart, AnimationSeekEvents, AnimationState, AnimationSync,
    AnimationTrigger, OverriddenParameter, ParameterLayout, PlayStateOptions, StateTarget,
};
use crate::montage::SlotReplacement;
use crate::tags::{ActiveTagTracker, AnimationTag, AnimationTagEvent, TagEventType, TagPayload};

/// Runtime inspection domain under which 2D sprite animators answer playback
/// row and history queries.
pub const SPRITE_PLAYBACK_INSPECTION_DOMAIN: &str = "acacia.animation2d";

pub mod checkpoints {
    use acacia_app::App;
    use acacia_core::Entity;
    use acacia_ecs::{Phase, ScheduleNodeKey, World};

    use crate::checkpoints::{
        AnimationCheckpoint, AnimationCheckpoints, CheckpointCaptureFn, CheckpointDomains, Pending, process_pending,
    };

    const RESTORE_SET: &str = "AnimationCheckpointRestore";
    const CAPTURE_SET: &str = "AnimationCheckpointCapture";

    /// Register a domain capture hook in `world`'s [`CheckpointDomains`]
    /// without inserting [`AnimationCheckpoints`], so worlds without a script
    /// host continue to report `NoCheckpointStore`.
    pub fn register_domain(world: &mut World, domain: u64, capture: CheckpointCaptureFn) {
        if world.get_resource::<CheckpointDomains>().is_none() {
            world.insert_resource(CheckpointDomains::default());
        }
        world
            .get_resource_mut::<CheckpointDomains>()
            .expect("CheckpointDomains inserted above")
            .insert(domain, capture);
    }

    /// Give `app` the [`AnimationCheckpoints`] store a script host's scripts
    /// capture into, and the two update-boundary systems that run them:
    /// restores early in the update, before scripts and networking see the
    /// frame, and captures late, after animation and every script of the frame.
    /// Calling it again changes nothing.
    pub fn install(app: &mut App) {
        if app.world.get_resource::<AnimationCheckpoints>().is_none() {
            app.add_resource(AnimationCheckpoints::new());
        }
        let namespace = u64::from_be_bytes(*b"ACANCKPT");
        app.schedule.upsert_exclusive_system(
            Phase::EarlyUpdate,
            ScheduleNodeKey::new(namespace, 0),
            RESTORE_SET,
            restore_pending,
        );
        app.schedule.upsert_exclusive_system(
            Phase::LateUpdate,
            ScheduleNodeKey::new(namespace, 1),
            CAPTURE_SET,
            capture_pending,
        );
        for next in ["script_active_transitions", "net_drain", "script_network_pump"] {
            app.schedule.configure_set_order(Phase::EarlyUpdate, RESTORE_SET, next);
        }
        for previous in [
            "AnimEvaluate2D",
            "AnimationFrameDemand",
            "AnimationTransformPropagate",
            "acacia::managed::late::finish",
        ] {
            app.schedule
                .configure_set_order(Phase::LateUpdate, previous, CAPTURE_SET);
        }
    }

    /// Queue a capture of `entity` under `domain` into `checkpoints` at the end
    /// of this update.
    pub fn request_domain(checkpoints: &AnimationCheckpoints, entity: Entity, domain: u64) -> AnimationCheckpoint {
        checkpoints.request_domain(entity, domain)
    }

    /// Run the captures the world's checkpoints have queued.
    pub fn capture_pending(world: &mut World) {
        process_pending(world, Pending::Capture);
    }

    /// Run the restores the world's checkpoints have queued.
    pub fn restore_pending(world: &mut World) {
        process_pending(world, Pending::Restore);
    }
}

// ---------------------------------------------------------------------------
// BoneMask
// ---------------------------------------------------------------------------

pub fn bone_mask_from_weights(weights: Vec<f32>) -> BoneMask {
    BoneMask { weights }
}

pub fn bone_mask_new_empty(bone_count: u16) -> BoneMask {
    BoneMask::new_empty(bone_count)
}

pub fn bone_mask_weights_mut(mask: &mut BoneMask) -> &mut Vec<f32> {
    &mut mask.weights
}

// ---------------------------------------------------------------------------
// ParameterLayout / Typed handles / AnimationParameters / Overrides
// ---------------------------------------------------------------------------

pub fn animation_float_named(name: &str) -> AnimationFloat {
    AnimationFloat::named(name)
}

pub fn animation_bool_named(name: &str) -> AnimationBool {
    AnimationBool::named(name)
}

pub fn animation_int_named(name: &str) -> AnimationInt {
    AnimationInt::named(name)
}

pub fn animation_trigger_named(name: &str) -> AnimationTrigger {
    AnimationTrigger::named(name)
}

/// The interned name a float parameter handle carries.
pub fn animation_float_name(parameter: &AnimationFloat) -> AnimationParameterName {
    parameter.interned()
}

/// The interned name a bool parameter handle carries.
pub fn animation_bool_name(parameter: &AnimationBool) -> AnimationParameterName {
    parameter.interned()
}

/// The interned name an int parameter handle carries.
pub fn animation_int_name(parameter: &AnimationInt) -> AnimationParameterName {
    parameter.interned()
}

/// The interned name a trigger parameter handle carries.
pub fn animation_trigger_name(parameter: &AnimationTrigger) -> AnimationParameterName {
    parameter.interned()
}

pub fn parameter_layout_float_names(layout: &ParameterLayout) -> &HashMap<String, u16> {
    &layout.float_names
}

pub fn parameter_layout_float_names_mut(layout: &mut ParameterLayout) -> &mut HashMap<String, u16> {
    &mut layout.float_names
}

pub fn parameter_layout_bool_names(layout: &ParameterLayout) -> &HashMap<String, u16> {
    &layout.bool_names
}

pub fn parameter_layout_bool_names_mut(layout: &mut ParameterLayout) -> &mut HashMap<String, u16> {
    &mut layout.bool_names
}

pub fn parameter_layout_int_names(layout: &ParameterLayout) -> &HashMap<String, u16> {
    &layout.int_names
}

pub fn parameter_layout_int_names_mut(layout: &mut ParameterLayout) -> &mut HashMap<String, u16> {
    &mut layout.int_names
}

pub fn parameter_layout_trigger_names(layout: &ParameterLayout) -> &HashMap<String, u16> {
    &layout.trigger_names
}

pub fn parameter_layout_trigger_names_mut(layout: &mut ParameterLayout) -> &mut HashMap<String, u16> {
    &mut layout.trigger_names
}

pub fn parameter_layout_vec3_names(layout: &ParameterLayout) -> &HashMap<String, u16> {
    &layout.vec3_names
}

pub fn parameter_layout_vec3_names_mut(layout: &mut ParameterLayout) -> &mut HashMap<String, u16> {
    &mut layout.vec3_names
}

pub fn parameter_layout_float_defaults(layout: &ParameterLayout) -> &[f32] {
    &layout.float_defaults
}

pub fn parameter_layout_float_defaults_mut(layout: &mut ParameterLayout) -> &mut Vec<f32> {
    &mut layout.float_defaults
}

pub fn parameter_layout_bool_defaults(layout: &ParameterLayout) -> &[bool] {
    &layout.bool_defaults
}

pub fn parameter_layout_bool_defaults_mut(layout: &mut ParameterLayout) -> &mut Vec<bool> {
    &mut layout.bool_defaults
}

pub fn parameter_layout_int_defaults(layout: &ParameterLayout) -> &[i32] {
    &layout.int_defaults
}

pub fn parameter_layout_int_defaults_mut(layout: &mut ParameterLayout) -> &mut Vec<i32> {
    &mut layout.int_defaults
}

pub fn parameter_layout_vec3_defaults(layout: &ParameterLayout) -> &[Vec3] {
    &layout.vec3_defaults
}

pub fn parameter_layout_vec3_defaults_mut(layout: &mut ParameterLayout) -> &mut Vec<Vec3> {
    &mut layout.vec3_defaults
}

pub fn parameter_layout_kind_of(layout: &ParameterLayout, name: &str) -> Option<AnimationParameterKind> {
    layout.kind_of(name)
}

/// The byte a parameter kind crosses the C ABI as: the value of the C#
/// `AnimationParameterKind` member of the same name.
pub const fn animation_parameter_kind_raw(kind: AnimationParameterKind) -> u8 {
    match kind {
        AnimationParameterKind::Float => 0,
        AnimationParameterKind::Bool => 1,
        AnimationParameterKind::Int => 2,
        AnimationParameterKind::Trigger => 3,
        AnimationParameterKind::Vec3 => 4,
    }
}

pub fn parameter_layout_float_index(layout: &ParameterLayout, name: &str) -> Option<u16> {
    layout.float_index(name)
}

pub fn parameter_layout_bool_index(layout: &ParameterLayout, name: &str) -> Option<u16> {
    layout.bool_index(name)
}

pub fn parameter_layout_int_index(layout: &ParameterLayout, name: &str) -> Option<u16> {
    layout.int_index(name)
}

pub fn parameter_layout_trigger_index(layout: &ParameterLayout, name: &str) -> Option<u16> {
    layout.trigger_index(name)
}

pub fn parameter_layout_vec3_index(layout: &ParameterLayout, name: &str) -> Option<u16> {
    layout.vec3_index(name)
}

pub fn parameter_layout_float_count(layout: &ParameterLayout) -> u16 {
    layout.float_count()
}

pub fn parameter_layout_bool_count(layout: &ParameterLayout) -> u16 {
    layout.bool_count()
}

pub fn parameter_layout_int_count(layout: &ParameterLayout) -> u16 {
    layout.int_count()
}

pub fn parameter_layout_trigger_count(layout: &ParameterLayout) -> u16 {
    layout.trigger_count()
}

pub fn parameter_layout_vec3_count(layout: &ParameterLayout) -> u16 {
    layout.vec3_count()
}

pub fn animation_parameters_floats(params: &AnimationParameters) -> &[f32] {
    &params.floats
}

pub fn animation_parameters_floats_mut(params: &mut AnimationParameters) -> &mut Vec<f32> {
    &mut params.floats
}

pub fn animation_parameters_bools(params: &AnimationParameters) -> &[bool] {
    &params.bools
}

pub fn animation_parameters_bools_mut(params: &mut AnimationParameters) -> &mut Vec<bool> {
    &mut params.bools
}

pub fn animation_parameters_ints(params: &AnimationParameters) -> &[i32] {
    &params.ints
}

pub fn animation_parameters_ints_mut(params: &mut AnimationParameters) -> &mut Vec<i32> {
    &mut params.ints
}

pub fn animation_parameters_triggers(params: &AnimationParameters) -> &[bool] {
    &params.triggers
}

pub fn animation_parameters_triggers_mut(params: &mut AnimationParameters) -> &mut Vec<bool> {
    &mut params.triggers
}

pub fn animation_parameters_vec3s(params: &AnimationParameters) -> &[Vec3] {
    &params.vec3s
}

pub fn animation_parameters_vec3s_mut(params: &mut AnimationParameters) -> &mut Vec<Vec3> {
    &mut params.vec3s
}

pub fn remap_parameters(
    old_layout: &ParameterLayout,
    old_params: &AnimationParameters,
    new_layout: &ParameterLayout,
) -> AnimationParameters {
    let mut remapped = AnimationParameters::new(new_layout);

    for (name, &new_index) in &new_layout.float_names {
        if let Some(old_index) = old_layout.float_index(name)
            && let Some(value) = old_params.floats.get(old_index as usize)
        {
            remapped.floats[new_index as usize] = *value;
        }
    }

    for (name, &new_index) in &new_layout.bool_names {
        if let Some(old_index) = old_layout.bool_index(name)
            && let Some(value) = old_params.bools.get(old_index as usize)
        {
            remapped.bools[new_index as usize] = *value;
        }
    }

    for (name, &new_index) in &new_layout.int_names {
        if let Some(old_index) = old_layout.int_index(name)
            && let Some(value) = old_params.ints.get(old_index as usize)
        {
            remapped.ints[new_index as usize] = *value;
        }
    }

    for (name, &new_index) in &new_layout.trigger_names {
        if let Some(old_index) = old_layout.trigger_index(name)
            && let Some(value) = old_params.triggers.get(old_index as usize)
        {
            remapped.triggers[new_index as usize] = *value;
        }
    }

    for (name, &new_index) in &new_layout.vec3_names {
        if let Some(old_index) = old_layout.vec3_index(name)
            && let Some(value) = old_params.vec3s.get(old_index as usize)
        {
            remapped.vec3s[new_index as usize] = *value;
        }
    }

    remapped
}

pub fn overrides_are_valid(overrides: &[OverriddenParameter]) -> bool {
    crate::graph::overrides::is_valid(overrides)
}

pub fn set_owned_parameter(
    overrides: &mut Vec<OverriddenParameter>,
    parameters: &mut AnimationParameters,
    layout: &ParameterLayout,
    owner: PlaybackOwner,
    name: &str,
    value: Value,
) -> bool {
    crate::graph::overrides::set_owned_parameter(overrides, parameters, layout, owner, name, value)
}

pub fn release_owned_parameters(
    overrides: &mut Vec<OverriddenParameter>,
    parameters: &mut AnimationParameters,
    layout: &ParameterLayout,
    owner: PlaybackOwner,
) {
    crate::graph::overrides::release_owned_parameters(overrides, parameters, layout, owner);
}

// ---------------------------------------------------------------------------
// State / Montage playback option validators
// ---------------------------------------------------------------------------

pub fn animation_state_target(state: &AnimationState) -> StateTarget {
    state.target()
}

pub fn animation_restart_from_raw(raw: u8) -> Option<AnimationRestart> {
    AnimationRestart::from_raw(raw)
}

pub fn animation_sync_from_raw(raw: u8) -> Option<AnimationSync> {
    AnimationSync::from_raw(raw)
}

pub fn animation_seek_events_from_raw(raw: u8) -> Option<AnimationSeekEvents> {
    AnimationSeekEvents::from_raw(raw)
}

pub const fn slot_replacement_from_raw(raw: u8) -> Option<SlotReplacement> {
    SlotReplacement::from_raw(raw)
}

/// Fade seconds as a state play or follow-on takes them: finite and not negative.
pub fn check_fade_seconds(seconds: f32) -> Result<f32, AnimationPlayError> {
    if seconds.is_finite() && seconds >= 0.0 {
        Ok(seconds)
    } else {
        Err(AnimationPlayError::InvalidFade)
    }
}

/// A state play's options, checked as scripts and the C ABI give them.
pub fn check_play_state(
    fade: AnimationFade,
    restart: AnimationRestart,
    sync: AnimationSync,
    owner: PlaybackOwner,
) -> Result<PlayStateOptions, AnimationPlayError> {
    let seconds = check_fade_seconds(fade.seconds)?;
    Ok(PlayStateOptions {
        fade: seconds,
        curve: fade.curve,
        restart,
        sync,
        owner,
    })
}

/// A montage play's speed, which must be finite.
pub fn check_montage_speed(speed: f32) -> Result<f32, AnimationPlayError> {
    if speed.is_finite() {
        Ok(speed)
    } else {
        Err(AnimationPlayError::InvalidSpeed)
    }
}

/// A state seek's normalized time, which must be finite.
pub fn check_seek_state(normalized: f32) -> Result<f32, &'static str> {
    if normalized.is_finite() {
        Ok(normalized)
    } else {
        Err("seek time must be finite")
    }
}

// ---------------------------------------------------------------------------
// AnimationTag / AnimationTagEvent / ActiveTagTracker
// ---------------------------------------------------------------------------

pub fn animation_tag_new(name: String, start_time: f32, end_time: f32, payload: TagPayload) -> AnimationTag {
    AnimationTag {
        name,
        start_time,
        end_time,
        payload,
    }
}

pub fn animation_tag_start_time(tag: &AnimationTag) -> f32 {
    tag.start_time
}

pub fn animation_tag_end_time(tag: &AnimationTag) -> f32 {
    tag.end_time
}

pub fn animation_tag_payload(tag: &AnimationTag) -> &TagPayload {
    &tag.payload
}

pub fn animation_tag_event_new(
    entity: Entity,
    tag_name: String,
    event_type: TagEventType,
    payload: TagPayload,
) -> AnimationTagEvent {
    AnimationTagEvent {
        entity,
        tag_name,
        event_type,
        payload,
    }
}

pub fn tag_event_payload(event: &AnimationTagEvent) -> &TagPayload {
    &event.payload
}

pub fn active_tag_tracker_tags(tracker: &ActiveTagTracker) -> &HashMap<String, TagPayload> {
    &tracker.active_tags
}

/// Publish one [`AnimationTagEvent`] onto the unified [`acacia_events::EngineEventQueue`]
/// using the wire payload layout read by C# `AnimationTagEvent.DispatchEngineEvent`.
pub fn push_animation_tag_engine_event(
    queue: &mut acacia_events::EngineEventQueue,
    entity: Entity,
    tag_name: &str,
    event_type: TagEventType,
    payload: &TagPayload,
) {
    let phase = match event_type {
        TagEventType::Enter => acacia_events::EventPhase::Start,
        TagEventType::Exit => acacia_events::EventPhase::End,
    };
    let mut draft = acacia_events::EventDraft::new(acacia_events::EventId::ANIMATION_TAG, phase);
    draft.source_entity = entity;
    draft.value_shape = Some(acacia_events::ValueShape::List);
    queue.push_with_arena(draft, |writer| encode_tag_payload(writer, tag_name, payload));
}

fn encode_tag_payload(writer: &mut acacia_events::ArenaWriter<'_>, tag_name: &str, payload: &TagPayload) -> bool {
    if !writer.write_str(tag_name) {
        return false;
    }
    match payload {
        TagPayload::None => writer.write_u32(0),
        TagPayload::Map(map) => {
            let mut entries: Vec<_> = map.iter().collect();
            entries.sort_by(|a, b| a.0.cmp(b.0));
            let Ok(count) = u32::try_from(entries.len()) else {
                return false;
            };
            if !writer.write_u32(count) {
                return false;
            }
            for (key, value) in entries {
                if !writer.write_str(key) {
                    return false;
                }
                let ok = match value {
                    Value::Float(v) => writer.write_u8(0) && writer.write_f32(*v as f32),
                    Value::Int(v) => i32::try_from(*v).is_ok_and(|n| writer.write_u8(1) && writer.write_i32(n)),
                    Value::Bool(v) => writer.write_u8(2) && writer.write_u8(u8::from(*v)),
                    Value::String(s) => writer.write_u8(3) && writer.write_str(s),
                    Value::Vec3(v) => {
                        writer.write_u8(4) && writer.write_f32(v.x) && writer.write_f32(v.y) && writer.write_f32(v.z)
                    }
                    Value::Asset(id) => writer.write_u8(5) && writer.write_bytes(id.value().as_bytes()),
                    _ => false,
                };
                if !ok {
                    return false;
                }
            }
            true
        }
    }
}
