use crate::DynamicScriptFields;

/// Canonical tracked script fields, shared by native and managed storage.
#[derive(Clone)]
pub struct ScriptFieldSnapshot {
    pub fixed: Vec<u8>,
    pub dynamic: DynamicScriptFields,
}
