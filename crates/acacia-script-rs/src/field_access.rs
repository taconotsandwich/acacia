use alloc::{boxed::Box, string::String, vec::Vec};
use core::any::Any;

use acacia_binary::Value;
use acacia_ecs::{ComponentTypeId, Entity, World};

pub type ScriptFieldValues = Vec<(String, Value)>;
pub type PreparedScriptFields = Box<dyn Any + Send + Sync>;
pub type PrepareScriptFieldsFn =
    fn(&World, Option<Entity>, ComponentTypeId, &[u8]) -> Result<PreparedScriptFields, ScriptFieldAccessError>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScriptFieldAccessError {
    MissingComponent,
    InvalidPayload,
    FieldTypeMismatch,
    Fault,
}

impl core::fmt::Display for ScriptFieldAccessError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::MissingComponent => f.write_str("native script component is missing"),
            Self::InvalidPayload => f.write_str("invalid native script field payload"),
            Self::FieldTypeMismatch => f.write_str("native script field type mismatch"),
            Self::Fault => f.write_str("native script field access faulted"),
        }
    }
}

impl core::error::Error for ScriptFieldAccessError {}

/// Generated access to declared fields in a script's actual typed ECS column.
#[derive(Clone, Copy, Debug)]
pub struct ScriptFieldAccess {
    pub capture: fn(&World, Entity, ComponentTypeId) -> Result<ScriptFieldValues, ScriptFieldAccessError>,
    /// `None` constructs a new script; `Some` stages changes to an existing one.
    /// The returned value is detached. The caller commits it only after the
    /// whole incoming update has passed validation.
    pub prepare: PrepareScriptFieldsFn,
}

#[cfg(feature = "plugin")]
mod generated {
    use super::*;
    use acacia_ecs::WorldAccess;
    use acacia_script_fields::AuthoredScriptFields;

    use crate::{fields::DeserializeFields, read_component};

    pub trait CaptureScriptFields {
        fn acacia_capture_fields(&self) -> ScriptFieldValues;
    }

    pub fn capture<T: CaptureScriptFields + 'static>(
        world: &World,
        entity: Entity,
        component: ComponentTypeId,
    ) -> Result<ScriptFieldValues, ScriptFieldAccessError> {
        acacia_dylib::guard_entry_point("capture script fields", || {
            let value = read_component::<T>(WorldAccess::from_shared(world), entity, component)
                .ok_or(ScriptFieldAccessError::MissingComponent)?;
            Ok(value.acacia_capture_fields())
        })
        .map_err(|_| ScriptFieldAccessError::Fault)?
    }

    pub fn prepare<T: DeserializeFields + Default + Clone + Send + Sync + 'static>(
        world: &World,
        entity: Option<Entity>,
        component: ComponentTypeId,
        payload: &[u8],
    ) -> Result<PreparedScriptFields, ScriptFieldAccessError> {
        acacia_dylib::guard_entry_point("prepare script fields", || {
            let fields = AuthoredScriptFields::parse(payload).map_err(|_| ScriptFieldAccessError::InvalidPayload)?;
            let mut value = match entity {
                Some(entity) => read_component::<T>(WorldAccess::from_shared(world), entity, component)
                    .ok_or(ScriptFieldAccessError::MissingComponent)?
                    .clone(),
                None => T::default(),
            };
            value
                .acacia_deserialize_fields(&fields)
                .map_err(|_| ScriptFieldAccessError::FieldTypeMismatch)?;
            Ok(Box::new(value) as PreparedScriptFields)
        })
        .map_err(|_| ScriptFieldAccessError::Fault)?
    }
}

#[cfg(feature = "plugin")]
pub use generated::CaptureScriptFields;
#[cfg(feature = "plugin")]
pub(crate) use generated::{capture, prepare};
