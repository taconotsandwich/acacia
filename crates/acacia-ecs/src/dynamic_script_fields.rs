use std::collections::HashMap;

/// Encoding used for an ECS-backed dynamic serialized field value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum DynamicFieldEncoding {
    /// Generated managed binary format for efficient runtime sync.
    Binary = 0,
}

impl DynamicFieldEncoding {
    pub fn from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::Binary),
            _ => None,
        }
    }
}

/// One dynamic serialized field value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DynamicFieldValue {
    pub encoding: DynamicFieldEncoding,
    pub bytes: Vec<u8>,
}

impl DynamicFieldValue {
    pub fn binary(bytes: Vec<u8>) -> Self {
        Self {
            encoding: DynamicFieldEncoding::Binary,
            bytes,
        }
    }
}

/// ECS component storing variable-size serialized fields for attached scripts.
///
/// Fixed-size fields stay in the generated field blob component. This component
/// holds fields that cannot live in a fixed-layout struct, such as strings,
/// lists, arrays, and dictionaries.
#[derive(Debug, Clone, Default)]
pub struct DynamicScriptFields {
    pub scripts: HashMap<u64, HashMap<String, DynamicFieldValue>>,
}

impl DynamicScriptFields {
    pub fn is_empty(&self) -> bool {
        self.scripts.values().all(HashMap::is_empty)
    }

    pub fn get(&self, type_id: u64, field_name: &str) -> Option<&DynamicFieldValue> {
        self.scripts.get(&type_id)?.get(field_name)
    }

    pub fn set(&mut self, type_id: u64, field_name: String, value: DynamicFieldValue) {
        self.scripts
            .entry(type_id)
            .or_default()
            .insert(field_name, value);
    }

    pub fn remove_script(&mut self, type_id: u64) {
        self.scripts.remove(&type_id);
    }
}
