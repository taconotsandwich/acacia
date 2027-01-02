use acacia_core::{Quaternion, Vector2, Vector3};
use std::marker::PhantomData;

use acacia_app::Time;

use crate::controls::InputMapFrame;
use crate::engine::InputState;
use crate::hash::HashMap;
use crate::script_session::RUST_SCRIPT_SESSION;
use crate::{Input, InputUser, MapId};

mod history;
pub(crate) use history::{FixedActionRecord, FixedFrameRecord, FrameCursor};
pub use history::{FixedActionSample, FixedFrameSample, InputButtonState};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum FixedFrameError {
    #[error("input user is invalid or has been removed")]
    InvalidUser,
    #[error("input map is unavailable")]
    InvalidMap,
    #[error("fixed input reader is invalid")]
    InvalidReader,
    #[error("fixed input reader handles are exhausted")]
    HandlesExhausted,
}

struct FrameReader {
    user: InputUser,
    map: MapId,
    /// The script session whose end releases the reader; `None` for one its
    /// owner releases itself.
    session: Option<u64>,
    cursor: history::FrameCursor,
}

#[derive(Default)]
pub(crate) struct FixedReaders {
    next_id: u64,
    readers: HashMap<u64, FrameReader>,
}

impl FixedReaders {
    pub(crate) fn clear(&mut self) {
        self.readers.clear();
    }

    /// Release every reader the script session `session` allocated.
    pub(crate) fn release_session(&mut self, session: u64) {
        self.readers.retain(|_, reader| reader.session != Some(session));
    }
}

pub struct PreparedFixedFrame {
    pub frame: FixedFrameSample,
    reader: u64,
    previous_frame: u64,
    cursor: history::FrameCursor,
}

impl InputState {
    /// Allocate a reader of `user`'s frames of `map`, starting at the latest
    /// frame. The end of the script session `session` releases it; a reader
    /// with no session lives until [`Self::release_fixed_reader`].
    pub fn allocate_fixed_reader(
        &mut self,
        user: InputUser,
        map: MapId,
        session: Option<u64>,
    ) -> Result<u64, FixedFrameError> {
        self.user(user).map_err(|_| FixedFrameError::InvalidUser)?;
        if !self.action_maps.maps.values().any(|candidate| candidate.map_id == map) {
            return Err(FixedFrameError::InvalidMap);
        }
        let id = self
            .fixed_readers
            .next_id
            .checked_add(1)
            .ok_or(FixedFrameError::HandlesExhausted)?;
        self.fixed_readers.next_id = id;
        self.fixed_readers.readers.insert(
            id,
            FrameReader {
                user,
                map,
                session,
                cursor: history::FrameCursor { last_frame: self.frame },
            },
        );
        Ok(id)
    }

    pub fn release_fixed_reader(&mut self, reader: u64) -> bool {
        self.fixed_readers.readers.remove(&reader).is_some()
    }

    /// Whether any fixed reader is allocated, so a fixed step has someone to sample for.
    pub fn has_fixed_readers(&self) -> bool {
        !self.fixed_readers.readers.is_empty()
    }

    pub fn prepare_fixed_frame(&self, reader: u64, tick: u32) -> Result<PreparedFixedFrame, FixedFrameError> {
        let reader_state = self
            .fixed_readers
            .readers
            .get(&reader)
            .ok_or(FixedFrameError::InvalidReader)?;
        let mut cursor = reader_state.cursor.clone();
        let frame = self.sample_fixed_frame(reader_state.user, reader_state.map, &mut cursor, tick)?;
        Ok(PreparedFixedFrame {
            frame,
            reader,
            previous_frame: reader_state.cursor.last_frame,
            cursor,
        })
    }

    /// The user's frame of `map` since `cursor`, which moves to the
    /// latest frame.
    pub(crate) fn sample_fixed_frame(
        &self,
        user: InputUser,
        map: MapId,
        cursor: &mut FrameCursor,
        tick: u32,
    ) -> Result<FixedFrameSample, FixedFrameError> {
        let user = self.user(user).map_err(|_| FixedFrameError::InvalidUser)?;
        let map = self
            .action_maps
            .maps
            .values()
            .find(|candidate| candidate.map_id == map)
            .ok_or(FixedFrameError::InvalidMap)?;
        let mut actions = map.actions.values().map(|action| action.action_id).collect::<Vec<_>>();
        actions.sort_by_key(|action| action.0);
        Ok(history::sample(&user.fixed_history, cursor, tick, &actions))
    }

    pub fn commit_fixed_frame(&mut self, prepared: PreparedFixedFrame) -> Result<(), FixedFrameError> {
        let reader = self
            .fixed_readers
            .readers
            .get_mut(&prepared.reader)
            .ok_or(FixedFrameError::InvalidReader)?;
        if reader.cursor.last_frame != prepared.previous_frame {
            return Err(FixedFrameError::InvalidReader);
        }
        reader.cursor = prepared.cursor;
        Ok(())
    }
}

/// A Rust script's subscription to one user's frames of map `M` at each
/// fixed step, from [`Input::subscribe_fixed_step`]: the twin of a generated
/// map's C# `FixedStep` event. It lives until it is unsubscribed or the Rust
/// scripts' session ends.
pub struct InputFixedStepReader<M> {
    reader: u64,
    frame: PhantomData<fn() -> M>,
}

impl<M: InputMapFrame> InputFixedStepReader<M> {
    /// The user's frame since this reader's previous read, read once per
    /// fixed step from `FixedUpdate`: a press reaches it once, delta controls
    /// are summed and other values taken at the latest frame. The frame's
    /// tick is `time`'s fixed tick count.
    pub fn read(&self, input: &mut Input, time: &Time) -> Result<M, FixedFrameError> {
        let prepared = input
            .state
            .prepare_fixed_frame(self.reader, time.fixed_tick_count() as u32)?;
        let frame = M::from_sample(&prepared.frame);
        input.state.commit_fixed_frame(prepared)?;
        Ok(frame)
    }
}

impl Input {
    /// Subscribes to `user`'s frames of map `M` at each fixed step, from the
    /// latest frame on.
    pub fn subscribe_fixed_step<M: InputMapFrame>(
        &mut self,
        user: InputUser,
    ) -> Result<InputFixedStepReader<M>, FixedFrameError> {
        let reader = self
            .state
            .allocate_fixed_reader(user, M::MAP, Some(RUST_SCRIPT_SESSION))?;
        Ok(InputFixedStepReader {
            reader,
            frame: PhantomData,
        })
    }

    /// Ends the subscription `reader`; false when it had already ended.
    pub fn unsubscribe_fixed_step<M>(&mut self, reader: InputFixedStepReader<M>) -> bool {
        self.state.release_fixed_reader(reader.reader)
    }
}

pub(crate) fn capture_frame(
    state: &crate::users::UserState,
    maps: &crate::mapping::ActionMapSet,
    frame: u64,
    snapshot: &crate::FrameInput,
) -> FixedFrameRecord {
    let active = crate::mapping::context_maps(maps, &state.context_stack, state.active_scheme.as_deref());
    let mut actions = Vec::new();
    for map in maps.maps.values() {
        let active = active.iter().any(|candidate| candidate.name == map.name);
        for action in map.actions.values() {
            let previous = state
                .fixed_history
                .back()
                .and_then(|record| record.actions.iter().find(|entry| entry.action == action.action_id));
            let value = state.intent_log.current_value(action.action_id);
            let value = if matches!(value, crate::InputValue::None) {
                typed_neutral(maps, &action.value_type)
            } else {
                value
            };
            let value = if active {
                value
            } else {
                crate::mapping::neutral_value(&value)
            };
            let press_count = if active {
                snapshot
                    .actions
                    .iter()
                    .filter(|event| event.action_id == action.action_id && event.phase == crate::ActionPhase::Started)
                    .count() as u32
            } else {
                0
            };
            let mut release_count = snapshot
                .actions
                .iter()
                .filter(|event| event.action_id == action.action_id && event.phase == crate::ActionPhase::Canceled)
                .count() as u32;
            if !active && previous.is_some_and(|entry| entry.pressed) {
                release_count = release_count.max(1);
            }
            actions.push(FixedActionRecord {
                action: action.action_id,
                active,
                value,
                pressed: active && state.intent_log.is_pressed(action.action_id),
                is_delta: snapshot.delta_actions.contains(&action.action_id),
                press_count,
                release_count,
            });
        }
    }
    FixedFrameRecord { frame, actions }
}

fn typed_neutral(maps: &crate::mapping::ActionMapSet, kind: &crate::InputValueKind) -> crate::InputValue {
    use crate::{InputValue as Value, InputValueKind as Kind};
    match kind {
        Kind::Button => Value::Button(false),
        Kind::Axis => Value::Axis(0.0),
        Kind::Vector2 => Value::Vector2(Vector2::ZERO),
        Kind::Vector3 => Value::Vector3(Vector3::ZERO),
        Kind::Quaternion => Value::Quaternion(Quaternion::IDENTITY),
        Kind::Pose => Value::Pose {
            position: Vector3::ZERO,
            rotation: Quaternion::IDENTITY,
        },
        Kind::Custom(name) => {
            maps.custom_value_schema(crate::custom_value_type_id(name))
                .map_or(Value::None, |schema| Value::Custom {
                    type_id: schema.type_id,
                    schema_hash: schema.schema_hash,
                    actuated: false,
                    actuation_amount: 0.0,
                    bytes: vec![0; schema.payload_size as usize],
                })
        }
        _ => Value::None,
    }
}

pub(crate) fn binding_is_delta(binding: &crate::mapping::Binding) -> bool {
    binding
        .processors
        .iter()
        .any(|processor| matches!(processor, crate::processor::Processor::ScaleByDeltaTime))
        || match &binding.source {
            crate::mapping::BindingSource::Simple { path } => delta_path(path),
            crate::mapping::BindingSource::Usage { .. } => false,
            crate::mapping::BindingSource::Composite(composite) => match composite {
                crate::mapping::CompositeBinding::OneModifier { binding, .. }
                | crate::mapping::CompositeBinding::TwoModifier { binding, .. } => delta_path(binding),
                crate::mapping::CompositeBinding::TwoKey { negative, positive } => {
                    delta_path(negative) || delta_path(positive)
                }
                crate::mapping::CompositeBinding::Directions { up, down, left, right } => {
                    [up, down, left, right].into_iter().any(|path| delta_path(path))
                }
            },
        }
}

fn delta_path(path: &str) -> bool {
    let mut parts = path.splitn(3, '/');
    match (parts.next(), parts.next(), parts.next()) {
        (Some("Mouse"), Some(control), nested) => {
            matches!(nested.unwrap_or(control), "Delta" | "ScrollDelta")
        }
        (Some("TouchScreen"), Some(finger), Some("Delta")) => finger
            .strip_prefix("Finger")
            .and_then(|index| index.parse::<usize>().ok())
            .is_some_and(|index| index < crate::raw::touch::MAX_FINGERS),
        _ => false,
    }
}

pub fn prepare_world_frame(world: &acacia_ecs::World, reader: u64) -> Result<PreparedFixedFrame, FixedFrameError> {
    let tick = world
        .get_resource::<acacia_ecs::FixedTimestep>()
        .ok_or(FixedFrameError::InvalidReader)?
        .tick_count as u32;
    let input = world.get_resource::<Input>().ok_or(FixedFrameError::InvalidReader)?;
    InputState::of(&input).prepare_fixed_frame(reader, tick)
}

#[cfg(test)]
#[path = "tests/fixed/reader.rs"]
mod tests;
