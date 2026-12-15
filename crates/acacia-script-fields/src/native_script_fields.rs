use alloc::{collections::BTreeMap, string::String, sync::Arc, vec::Vec};
use core::fmt;

use acacia_ecs::{ComponentTypeId, Entity, Resource, World};

use acacia_binary::{Table, Value};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScriptFieldAccessError {
    MissingComponent,
    InvalidPayload,
    FieldTypeMismatch,
    Fault,
}

impl fmt::Display for ScriptFieldAccessError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingComponent => f.write_str("native script component is missing"),
            Self::InvalidPayload => f.write_str("invalid native script field payload"),
            Self::FieldTypeMismatch => f.write_str("native script field type mismatch"),
            Self::Fault => f.write_str("native script field access faulted"),
        }
    }
}

impl core::error::Error for ScriptFieldAccessError {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeScriptReadError {
    Capture(ScriptFieldAccessError),
    MissingCapture,
}

impl fmt::Display for NativeScriptReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Capture(error) => write!(f, "native field capture failed: {error}"),
            Self::MissingCapture => f.write_str("native script has no generated field capture"),
        }
    }
}

impl core::error::Error for NativeScriptReadError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Capture(error) => Some(error),
            Self::MissingCapture => None,
        }
    }
}

impl From<ScriptFieldAccessError> for NativeScriptReadError {
    fn from(error: ScriptFieldAccessError) -> Self {
        Self::Capture(error)
    }
}

// Internal storage bridge: node persistence cannot depend on a script backend.
pub type NativeScriptReadFn =
    dyn Fn(&World, Entity, ComponentTypeId) -> Result<Vec<(String, Value)>, NativeScriptReadError> + Send + Sync;

#[derive(Clone)]
pub struct NativeScriptFieldReader {
    pub name: String,
    /// Each renamed field's key and the keys it was authored under before, in
    /// the order an authored read tries them.
    pub former_names: Vec<(String, Vec<String>)>,
    pub capture: Arc<NativeScriptReadFn>,
}

impl NativeScriptFieldReader {
    /// Move a value `table` holds under a renamed field's former key to the
    /// field's own key, the way the field reads it: its own key wins, else the
    /// first former key stored. Every former key is removed.
    pub fn rename_former_keys(&self, table: &mut Table) {
        for (name, former_names) in &self.former_names {
            for former in former_names {
                if let Some(value) = table.remove(former) {
                    table.entry(name.clone()).or_insert(value);
                }
            }
        }
    }
}

#[derive(Clone, Default)]
pub struct NativeScriptFieldReaders(pub BTreeMap<ComponentTypeId, NativeScriptFieldReader>);

impl Resource for NativeScriptFieldReaders {}

#[cfg(test)]
mod tests {
    use alloc::string::ToString;

    use super::*;

    #[test]
    fn capture_error_preserves_access_source() {
        let error = NativeScriptReadError::from(ScriptFieldAccessError::Fault);
        assert_eq!(error, NativeScriptReadError::Capture(ScriptFieldAccessError::Fault));
        assert_eq!(
            error.to_string(),
            "native field capture failed: native script field access faulted"
        );
        let source = core::error::Error::source(&error).expect("capture error has a source");
        assert_eq!(
            source.downcast_ref::<ScriptFieldAccessError>(),
            Some(&ScriptFieldAccessError::Fault)
        );
        assert!(core::error::Error::source(&NativeScriptReadError::MissingCapture).is_none());
    }
}
