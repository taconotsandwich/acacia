//! Cross-crate engine helpers, seal supertraits, and world-taking playback entry points for `acacia-tween`.

use std::sync::Arc;

use acacia_core::{Color, ComponentTypeId, Entity, Quaternion, Vector2, Vector3, Vector4};
use acacia_ecs::world::World;
use acacia_value::{Value, ValueShape};

use crate::handle::TweenWait;
use crate::id::SlotId;
use crate::runtime::Control;
use crate::{
    Tween, TweenBinding, TweenBindings, TweenCancellationToken, TweenClip, TweenClock, TweenCycleMode, TweenError,
    TweenHandle, TweenId, TweenOutcome, TweenRepeat, TweenResult, TweenSequence, TweenSettings, TweenSnapshot,
    TweenTarget, TweenType,
};

pub use crate::runtime::OneShotSequence;
pub use crate::tween::WorldTween;

/// Seal supertrait for [`TweenType`]: it keeps the tweenable shapes to the
/// engine's own and carries how each converts to the runtime's [`Value`].
pub trait TweenTypeSeal: Sized {
    const SHAPE: ValueShape;
    fn into_value(self) -> Value;
    fn from_value(value: Value) -> Option<Self>;
}

impl TweenTypeSeal for f32 {
    const SHAPE: ValueShape = ValueShape::Float;
    fn into_value(self) -> Value {
        Value::from_f32(self)
    }
    fn from_value(value: Value) -> Option<Self> {
        if let Value::Float(value) = value {
            Some(value as f32)
        } else {
            None
        }
    }
}

macro_rules! tween_type_seal {
    ($ty:ty, $shape:ident) => {
        impl TweenTypeSeal for $ty {
            const SHAPE: ValueShape = ValueShape::$shape;
            fn into_value(self) -> Value {
                Value::$shape(self)
            }
            fn from_value(value: Value) -> Option<Self> {
                if let Value::$shape(value) = value {
                    Some(value)
                } else {
                    None
                }
            }
        }
    };
}
tween_type_seal!(Vector2, Vec2);
tween_type_seal!(Vector3, Vec3);
tween_type_seal!(Vector4, Vec4);
tween_type_seal!(Quaternion, Quat);
tween_type_seal!(Color, Color);

/// Compile `clip` into its cached prepared representation ahead of playback.
pub fn clip_prepare(clip: &TweenClip) -> Result<(), TweenError> {
    clip.prepare()
}

/// A tween service with room for `capacity` playbacks, for a world that
/// installs its own rather than through [`crate::TweenPlugin::initialize`].
pub fn tween_new(capacity: u32) -> Tween {
    Tween::with_capacity(capacity.into()).expect("valid tween capacities")
}

/// Playback slots `tween` holds, live or free.
pub fn tween_capacity(tween: &Tween) -> usize {
    tween.capacity()
}

/// State of every live playback in `tween`, in storage order.
pub fn tween_snapshots(tween: &Tween) -> impl ExactSizeIterator<Item = TweenSnapshot> + '_ {
    tween.snapshots()
}

/// Encode `clip` in the tween asset format. Its targets and callbacks must all
/// be symbolic.
pub fn clip_serialize(clip: &TweenClip) -> Result<Vec<u8>, TweenError> {
    clip.serialize()
}

/// Decode a clip from the tween asset format.
pub fn clip_deserialize(bytes: &[u8]) -> Result<TweenClip, TweenError> {
    TweenClip::deserialize(bytes)
}

/// Start playing `clip` on `world` with no symbolic bindings.
pub fn clip_play(clip: &TweenClip, world: &mut World) -> Result<TweenHandle, TweenError> {
    crate::runtime::play(world, clip, TweenBindings::empty())
}

/// Start playing `clip` on `world` with symbolic `bindings`.
pub fn clip_play_with(
    clip: &TweenClip,
    world: &mut World,
    bindings: &TweenBindings,
) -> Result<TweenHandle, TweenError> {
    crate::runtime::play(world, clip, bindings)
}

/// Build a native world-callback clip node.
pub fn clip_callback(callback: impl Fn(&mut World) + Send + Sync + 'static) -> TweenClip {
    TweenClip::native_callback(callback)
}

/// Construct a [`TweenHandle`] from a raw [`TweenId`].
pub fn handle_new(id: TweenId) -> TweenHandle {
    TweenHandle::new(id)
}

/// Wait asynchronously until `handle` retires on `world`.
pub fn handle_wait_async(
    handle: &TweenHandle,
    world: &mut World,
    cancellation: Option<&TweenCancellationToken>,
) -> Result<TweenWait, TweenError> {
    handle.wait_async(world, cancellation)
}

/// Register a completion callback on `handle` in `world`.
pub fn handle_on_complete<'a>(
    handle: &'a TweenHandle,
    world: &mut World,
    callback: impl Fn(&mut World) + Send + Sync + 'static,
) -> Result<&'a TweenHandle, TweenError> {
    handle.on_complete(world, callback)
}

/// Register a termination callback on `handle` in `world`.
pub fn handle_on_terminated<'a>(
    handle: &'a TweenHandle,
    world: &mut World,
    callback: impl Fn(&mut World, TweenResult) + Send + Sync + 'static,
) -> Result<&'a TweenHandle, TweenError> {
    handle.on_terminated(world, callback)
}

/// Whether `handle` refers to a live playback in `world`, or one a script
/// started that is not yet admitted.
pub fn handle_is_active(handle: &TweenHandle, world: &World) -> bool {
    crate::runtime::is_active(world, handle.id())
}

/// Snapshot the live playback state for `handle`, or `None` once retired.
pub fn handle_get_snapshot(handle: &TweenHandle, world: &World) -> Option<TweenSnapshot> {
    handle.get_snapshot(world)
}

/// Pause `handle` in `world`.
pub fn handle_pause(handle: &TweenHandle, world: &mut World) -> Result<(), TweenError> {
    crate::runtime::control(world, handle, Control::Pause)
}

/// Resume `handle` in `world`.
pub fn handle_resume(handle: &TweenHandle, world: &mut World) -> Result<(), TweenError> {
    crate::runtime::control(world, handle, Control::Resume)
}

/// Kill `handle` in `world`.
pub fn handle_kill(handle: &TweenHandle, world: &mut World) -> Result<(), TweenError> {
    crate::runtime::control(world, handle, Control::Terminate(TweenOutcome::Killed))
}

/// Cancel `handle` in `world`.
pub fn handle_cancel(handle: &TweenHandle, world: &mut World) -> Result<(), TweenError> {
    crate::runtime::control(world, handle, Control::Terminate(TweenOutcome::Canceled))
}

/// Complete `handle` immediately in `world`.
pub fn handle_complete(handle: &TweenHandle, world: &mut World) -> Result<(), TweenError> {
    crate::runtime::control(world, handle, Control::Complete)
}

/// Seek `handle` to `seconds` in `world`.
pub fn handle_seek(handle: &TweenHandle, world: &mut World, seconds: f64) -> Result<(), TweenError> {
    crate::runtime::control(world, handle, crate::handle::seek_control(seconds)?)
}

/// Set normalized progress `[0, 1]` on `handle` in `world`.
pub fn handle_set_progress(handle: &TweenHandle, world: &mut World, progress: f64) -> Result<(), TweenError> {
    crate::runtime::set_progress(world, handle, progress)
}

/// Set playback time scale on `handle` in `world`.
pub fn handle_set_time_scale(handle: &TweenHandle, world: &mut World, time_scale: f32) -> Result<(), TweenError> {
    crate::runtime::control(world, handle, crate::handle::time_scale_control(time_scale)?)
}

/// Construct a [`TweenId`] from session and arena slot identity.
pub fn tween_id_new(session: u64, slot: SlotId) -> TweenId {
    TweenId::new(session, slot)
}

/// Session identifier carried by `id`.
pub const fn tween_id_session(id: TweenId) -> u64 {
    id.session
}

/// Arena slot identifier carried by `id`.
pub const fn tween_id_slot(id: TweenId) -> SlotId {
    id.slot
}

/// Build a native-backed output target seeded with `initial`.
pub fn target_output<T: TweenType>(
    initial: T,
    callback: impl Fn(&mut World, T) + Send + Sync + 'static,
) -> Result<TweenTarget<T>, TweenError> {
    TweenTarget::output(initial, callback)
}

/// Build a raw component-field target by [`ComponentTypeId`] and byte offset.
pub fn target_field<T: TweenType>(
    entity: Entity,
    component: ComponentTypeId,
    byte_offset: u32,
) -> Result<TweenTarget<T>, TweenError> {
    TweenTarget::field(entity, component, byte_offset)
}

/// Construct a [`TweenRepeat`] from a raw leg count and cycle mode.
pub fn repeat_from_legs(legs: u64, mode: TweenCycleMode) -> Result<TweenRepeat, TweenError> {
    TweenRepeat::from_legs(legs, mode)
}

/// Encode built-in clocks for ABI / wire transport.
pub fn clock_wire_code(clock: TweenClock) -> Option<u8> {
    clock.wire_code()
}

/// Validate `settings` against `duration`.
pub fn settings_validate(settings: &TweenSettings, duration: f64) -> Result<(), TweenError> {
    settings.validate(duration)
}

/// Resolve a registered component-field [`TweenBinding`].
pub fn binding_resolve<T: TweenType>(
    world: &World,
    component: ComponentTypeId,
    field_path: &str,
) -> Result<TweenBinding<T>, TweenError> {
    TweenBinding::resolve(world, component, field_path)
}

/// Component type id of `binding`.
pub fn binding_component_type<T: TweenType>(binding: &TweenBinding<T>) -> ComponentTypeId {
    binding.component_type()
}

/// Register a byte-accessible component field and return its [`TweenBinding`].
pub fn binding_register<T: TweenType>(
    world: &mut World,
    component: ComponentTypeId,
    field_path: &str,
    byte_offset: u32,
) -> Result<TweenBinding<T>, TweenError> {
    TweenBinding::register(world, component, field_path, byte_offset)
}

/// Register safe typed accessors for a native Rust component field.
pub fn binding_register_native<T: TweenType, C: Send + Sync + 'static>(
    world: &mut World,
    field_path: &str,
    byte_offset: u32,
    get: fn(&C) -> T,
    set: fn(&mut C, T),
) -> Result<TweenBinding<T>, TweenError> {
    TweenBinding::register_native(world, field_path, byte_offset, get, set)
}

/// Bind a named callback in `bindings`.
pub fn bindings_bind_callback(
    bindings: &mut TweenBindings,
    name: impl Into<Arc<str>>,
    callback: impl Fn(&mut World) + Send + Sync + 'static,
) -> Result<&mut TweenBindings, TweenError> {
    bindings.bind_callback(name, callback)
}

/// Append a native world callback to `sequence`.
pub fn sequence_append_callback(
    sequence: &mut TweenSequence,
    callback: impl Fn(&mut World) + Send + Sync + 'static,
) -> Result<&mut TweenSequence, TweenError> {
    sequence.append_callback(callback)
}

/// Insert a native world callback at `at_seconds` in `sequence`.
pub fn sequence_insert_callback(
    sequence: &mut TweenSequence,
    at_seconds: f64,
    callback: impl Fn(&mut World) + Send + Sync + 'static,
) -> Result<&mut TweenSequence, TweenError> {
    sequence.insert_callback(at_seconds, callback)
}

/// Play `sequence` on `world`.
pub fn sequence_play(sequence: &mut TweenSequence, world: &mut World) -> Result<TweenHandle, TweenError> {
    sequence.play_in_world(world, TweenBindings::empty())
}

/// Play `sequence` on `world` with symbolic `bindings`.
pub fn sequence_play_with(
    sequence: &mut TweenSequence,
    world: &mut World,
    bindings: &TweenBindings,
) -> Result<TweenHandle, TweenError> {
    sequence.play_in_world(world, bindings)
}

/// Play `sequence` on `world` and return an async wait handle.
pub fn sequence_play_async(
    sequence: &mut TweenSequence,
    world: &mut World,
    cancellation: Option<&TweenCancellationToken>,
) -> Result<TweenWait, TweenError> {
    sequence
        .play_in_world(world, TweenBindings::empty())?
        .wait_async(world, cancellation)
}

/// Play `sequence` on `world` with symbolic `bindings` and return an async wait handle.
pub fn sequence_play_async_with(
    sequence: &mut TweenSequence,
    world: &mut World,
    bindings: &TweenBindings,
    cancellation: Option<&TweenCancellationToken>,
) -> Result<TweenWait, TweenError> {
    sequence.play_in_world(world, bindings)?.wait_async(world, cancellation)
}

/// Kill any active playback started by `sequence`.
pub fn sequence_kill(sequence: &TweenSequence, world: &mut World) -> Result<(), TweenError> {
    sequence.kill_in_world(world)
}

/// Kill and dispose `sequence` on `world`.
pub fn sequence_dispose(sequence: &mut TweenSequence, world: &mut World) -> Result<(), TweenError> {
    sequence.dispose(world)
}
