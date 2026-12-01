use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ActionPhase {
    Waiting,
    Started,
    Performed,
    Canceled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ActionType {
    Button,
    Axis,
    Vector2,
    PassThrough,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ActionValueType {
    None,
    Button,
    Axis,
    Vector2,
    Vector3,
    Quaternion,
    Pose,
    Custom(String),
}

impl ActionValueType {
    pub const CUSTOM_HASH_PREFIX: &'static [u8] = b"Acacia.InputValueType:";

    pub fn from_action_type(action_type: ActionType) -> Self {
        match action_type {
            ActionType::Button => ActionValueType::Button,
            ActionType::Axis => ActionValueType::Axis,
            ActionType::Vector2 => ActionValueType::Vector2,
            ActionType::PassThrough => ActionValueType::None,
        }
    }

    pub fn from_binding_kind(binding_kind: ControlBindingKind) -> Self {
        match binding_kind {
            ControlBindingKind::None => ActionValueType::None,
            ControlBindingKind::Button => ActionValueType::Button,
            ControlBindingKind::Axis => ActionValueType::Axis,
            ControlBindingKind::Vector2 => ActionValueType::Vector2,
        }
    }

    pub fn from_editor_name(name: &str) -> Self {
        match name {
            "None" => ActionValueType::None,
            "InputValue" => ActionValueType::None,
            "Button" => ActionValueType::Button,
            "Axis" => ActionValueType::Axis,
            "Vector2" => ActionValueType::Vector2,
            "Vector3" => ActionValueType::Vector3,
            "Quaternion" => ActionValueType::Quaternion,
            "Pose" => ActionValueType::Pose,
            other => ActionValueType::Custom(other.to_string()),
        }
    }

    pub fn ffi_kind(&self) -> u8 {
        match self {
            ActionValueType::None => 0,
            ActionValueType::Button => 1,
            ActionValueType::Axis => 2,
            ActionValueType::Vector2 => 3,
            ActionValueType::Vector3 => 4,
            ActionValueType::Quaternion => 5,
            ActionValueType::Pose => 6,
            ActionValueType::Custom(_) => 255,
        }
    }

    pub fn type_id(&self) -> u64 {
        match self {
            ActionValueType::Custom(name) => custom_value_type_id(name),
            _ => 0,
        }
    }
}

pub fn custom_value_type_id(name: &str) -> u64 {
    let mut bytes = Vec::with_capacity(ActionValueType::CUSTOM_HASH_PREFIX.len() + name.len());
    bytes.extend_from_slice(ActionValueType::CUSTOM_HASH_PREFIX);
    bytes.extend_from_slice(name.as_bytes());
    xxhash_rust::xxh64::xxh64(&bytes, 0)
}

pub fn custom_value_schema_hash<'a>(name: &str, fields: impl IntoIterator<Item = (&'a str, &'a str)>) -> u64 {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"Acacia.InputValueSchema:");
    bytes.extend_from_slice(name.as_bytes());
    for (field_name, field_type) in fields {
        bytes.push(0);
        bytes.extend_from_slice(field_name.as_bytes());
        bytes.push(b':');
        bytes.extend_from_slice(field_type.as_bytes());
    }
    xxhash_rust::xxh64::xxh64(&bytes, 0)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomValueFieldSchema {
    pub name: String,
    pub field_type: String,
    pub offset: u32,
    pub size: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum CustomValueActuation {
    PayloadNonEmpty,
    Presence,
    None,
    Field {
        name: String,
        mode: CustomValueActuationMode,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum CustomValueActuationMode {
    NonDefault,
    BoolEquals(bool),
    Threshold(f32),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CustomValueSchema {
    pub name: String,
    pub type_id: u64,
    pub schema_hash: u64,
    pub payload_size: u32,
    pub fields: Vec<CustomValueFieldSchema>,
    pub actuation: CustomValueActuation,
}

impl CustomValueSchema {
    pub fn value(&self, bytes: impl Into<Vec<u8>>) -> ActionValue {
        let bytes = bytes.into();
        let (actuated, actuation_amount) = self.actuation_state(&bytes);
        ActionValue::custom_with_actuation(self.type_id, self.schema_hash, actuated, actuation_amount, bytes)
    }

    pub fn is_actuated(&self, bytes: &[u8]) -> bool {
        self.actuation_state(bytes).0
    }

    pub fn actuation_amount(&self, bytes: &[u8]) -> f32 {
        self.actuation_state(bytes).1
    }

    fn actuation_state(&self, bytes: &[u8]) -> (bool, f32) {
        if bytes.len() != self.payload_size as usize {
            return (false, 0.0);
        }

        match &self.actuation {
            CustomValueActuation::PayloadNonEmpty => {
                let actuated = !bytes.is_empty();
                (actuated, bool_amount(actuated))
            }
            CustomValueActuation::Presence => (true, 1.0),
            CustomValueActuation::None => (false, 0.0),
            CustomValueActuation::Field { name, mode } => self
                .fields
                .iter()
                .find(|field| field.name == *name)
                .and_then(|field| field_slice(bytes, field))
                .map(|field_bytes| field_actuation_state(field_bytes, name, &self.fields, *mode))
                .unwrap_or((false, 0.0)),
        }
    }
}

fn field_slice<'a>(payload: &'a [u8], field: &CustomValueFieldSchema) -> Option<&'a [u8]> {
    let start = usize::try_from(field.offset).ok()?;
    let size = usize::try_from(field.size).ok()?;
    let end = start.checked_add(size)?;
    payload.get(start..end)
}

fn field_actuation_state(
    field_bytes: &[u8],
    field_name: &str,
    fields: &[CustomValueFieldSchema],
    mode: CustomValueActuationMode,
) -> (bool, f32) {
    let Some(field) = fields.iter().find(|field| field.name == field_name) else {
        return (false, 0.0);
    };

    match mode {
        CustomValueActuationMode::BoolEquals(expected) => {
            let actuated = field.field_type == "bool" && read_bool(field_bytes).is_some_and(|value| value == expected);
            (actuated, bool_amount(actuated))
        }
        CustomValueActuationMode::NonDefault => field_non_default_state(field.field_type.as_str(), field_bytes),
        CustomValueActuationMode::Threshold(threshold) => {
            let amount = field_actuation_amount(field.field_type.as_str(), field_bytes);
            (amount >= threshold, amount)
        }
    }
}

fn field_non_default_state(field_type: &str, bytes: &[u8]) -> (bool, f32) {
    let amount = field_actuation_amount(field_type, bytes);
    let actuated = match field_type {
        "bool" => read_bool(bytes).unwrap_or(false),
        "float" => read_f32(bytes, 0).is_some_and(|value| value != 0.0),
        "int" => read_i32(bytes, 0).is_some_and(|value| value != 0),
        "Vector2" => read_f32(bytes, 0).unwrap_or(0.0) != 0.0 || read_f32(bytes, 4).unwrap_or(0.0) != 0.0,
        "Vector3" => {
            read_f32(bytes, 0).unwrap_or(0.0) != 0.0
                || read_f32(bytes, 4).unwrap_or(0.0) != 0.0
                || read_f32(bytes, 8).unwrap_or(0.0) != 0.0
        }
        "Quaternion" => !quaternion_is_identity(bytes, 0),
        "InputPose" => {
            read_f32(bytes, 0).unwrap_or(0.0) != 0.0
                || read_f32(bytes, 4).unwrap_or(0.0) != 0.0
                || read_f32(bytes, 8).unwrap_or(0.0) != 0.0
                || !quaternion_is_identity(bytes, 12)
        }
        _ => false,
    };
    (actuated, amount)
}

fn field_actuation_amount(field_type: &str, bytes: &[u8]) -> f32 {
    match field_type {
        "bool" => bool_amount(read_bool(bytes).unwrap_or(false)),
        "float" => read_f32(bytes, 0).map_or(0.0, f32::abs),
        "int" => read_i32(bytes, 0).map_or(0.0, |value| (value as f32).abs()),
        "Vector2" => {
            let x = read_f32(bytes, 0).unwrap_or(0.0);
            let y = read_f32(bytes, 4).unwrap_or(0.0);
            x.hypot(y)
        }
        "Vector3" => {
            let x = read_f32(bytes, 0).unwrap_or(0.0);
            let y = read_f32(bytes, 4).unwrap_or(0.0);
            let z = read_f32(bytes, 8).unwrap_or(0.0);
            (x * x + y * y + z * z).sqrt()
        }
        "Quaternion" => quaternion_angle_from_identity(bytes, 0).unwrap_or(0.0),
        "InputPose" => bool_amount(
            read_f32(bytes, 0).unwrap_or(0.0) != 0.0
                || read_f32(bytes, 4).unwrap_or(0.0) != 0.0
                || read_f32(bytes, 8).unwrap_or(0.0) != 0.0
                || !quaternion_is_identity(bytes, 12),
        ),
        _ => 0.0,
    }
}

fn bool_amount(value: bool) -> f32 {
    if value { 1.0 } else { 0.0 }
}

fn read_bool(bytes: &[u8]) -> Option<bool> {
    bytes.first().copied().map(|value| value != 0)
}

fn read_i32(bytes: &[u8], offset: usize) -> Option<i32> {
    let end = offset.checked_add(4)?;
    let raw: [u8; 4] = bytes.get(offset..end)?.try_into().ok()?;
    Some(i32::from_le_bytes(raw))
}

fn read_f32(bytes: &[u8], offset: usize) -> Option<f32> {
    let end = offset.checked_add(4)?;
    let raw: [u8; 4] = bytes.get(offset..end)?.try_into().ok()?;
    Some(f32::from_le_bytes(raw))
}

fn quaternion_is_identity(bytes: &[u8], offset: usize) -> bool {
    read_f32(bytes, offset).unwrap_or(0.0) == 0.0
        && read_f32(bytes, offset + 4).unwrap_or(0.0) == 0.0
        && read_f32(bytes, offset + 8).unwrap_or(0.0) == 0.0
        && read_f32(bytes, offset + 12).unwrap_or(1.0) == 1.0
}

fn quaternion_angle_from_identity(bytes: &[u8], offset: usize) -> Option<f32> {
    let x = read_f32(bytes, offset)?;
    let y = read_f32(bytes, offset + 4)?;
    let z = read_f32(bytes, offset + 8)?;
    let w = read_f32(bytes, offset + 12)?;
    let length = (x * x + y * y + z * z + w * w).sqrt();
    if length == 0.0 {
        return Some(std::f32::consts::PI);
    }
    let normalized_w = (w / length).abs().clamp(0.0, 1.0);
    Some(2.0 * normalized_w.acos())
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub enum ActionValue {
    #[default]
    None,
    Bool(bool),
    Axis(f32),
    Vector2([f32; 2]),
    Vector3([f32; 3]),
    Quaternion([f32; 4]),
    Pose {
        position: [f32; 3],
        rotation: [f32; 4],
    },
    Custom {
        type_id: u64,
        schema_hash: u64,
        actuated: bool,
        actuation_amount: f32,
        bytes: Vec<u8>,
    },
}

impl ActionValue {
    pub fn custom(type_id: u64, schema_hash: u64, bytes: impl Into<Vec<u8>>) -> Self {
        let bytes = bytes.into();
        let actuated = !bytes.is_empty();
        Self::custom_with_actuation(type_id, schema_hash, actuated, bool_amount(actuated), bytes)
    }

    pub fn custom_with_actuation(
        type_id: u64,
        schema_hash: u64,
        actuated: bool,
        actuation_amount: f32,
        bytes: impl Into<Vec<u8>>,
    ) -> Self {
        ActionValue::Custom {
            type_id,
            schema_hash,
            actuated,
            actuation_amount,
            bytes: bytes.into(),
        }
    }

    pub fn custom_named(name: &str, schema_hash: u64, bytes: impl Into<Vec<u8>>) -> Self {
        Self::custom(custom_value_type_id(name), schema_hash, bytes)
    }

    pub fn as_bool(&self) -> bool {
        match self {
            ActionValue::None => false,
            ActionValue::Bool(v) => *v,
            ActionValue::Axis(v) => *v != 0.0,
            ActionValue::Vector2([x, y]) => *x != 0.0 || *y != 0.0,
            ActionValue::Vector3([x, y, z]) => *x != 0.0 || *y != 0.0 || *z != 0.0,
            ActionValue::Quaternion([x, y, z, w]) => *x != 0.0 || *y != 0.0 || *z != 0.0 || *w != 1.0,
            ActionValue::Pose { position, rotation } => {
                position[0] != 0.0
                    || position[1] != 0.0
                    || position[2] != 0.0
                    || rotation[0] != 0.0
                    || rotation[1] != 0.0
                    || rotation[2] != 0.0
                    || rotation[3] != 1.0
            }
            ActionValue::Custom { actuated, .. } => *actuated,
        }
    }

    pub fn as_f32(&self) -> f32 {
        match self {
            ActionValue::None => 0.0,
            ActionValue::Bool(v) => {
                if *v {
                    1.0
                } else {
                    0.0
                }
            }
            ActionValue::Axis(v) => *v,
            ActionValue::Vector2([x, y]) => (x * x + y * y).sqrt(),
            ActionValue::Vector3([x, y, z]) => (x * x + y * y + z * z).sqrt(),
            ActionValue::Custom { actuation_amount, .. } => *actuation_amount,
            ActionValue::Quaternion(_) | ActionValue::Pose { .. } => 0.0,
        }
    }

    pub fn as_vec2(&self) -> [f32; 2] {
        match self {
            ActionValue::None => [0.0, 0.0],
            ActionValue::Bool(v) => {
                if *v {
                    [1.0, 0.0]
                } else {
                    [0.0, 0.0]
                }
            }
            ActionValue::Axis(v) => [*v, 0.0],
            ActionValue::Vector2(v) => *v,
            ActionValue::Vector3([x, y, _]) => [*x, *y],
            ActionValue::Custom { .. } => [0.0, 0.0],
            ActionValue::Quaternion(_) | ActionValue::Pose { .. } => [0.0, 0.0],
        }
    }

    pub fn custom_payload(&self) -> Option<(u64, u64, &[u8])> {
        match self {
            ActionValue::Custom {
                type_id,
                schema_hash,
                actuated: _,
                actuation_amount: _,
                bytes,
            } => Some((*type_id, *schema_hash, bytes.as_slice())),
            _ => None,
        }
    }

    pub fn ffi_parts(&self) -> ActionValueParts<'_> {
        match self {
            ActionValue::None => ActionValueParts {
                value_type: ActionValueType::None.ffi_kind(),
                ..ActionValueParts::EMPTY
            },
            ActionValue::Bool(value) => ActionValueParts {
                value_type: ActionValueType::Button.ffi_kind(),
                values: [if *value { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
                ..ActionValueParts::EMPTY
            },
            ActionValue::Axis(value) => ActionValueParts {
                value_type: ActionValueType::Axis.ffi_kind(),
                values: [*value, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
                ..ActionValueParts::EMPTY
            },
            ActionValue::Vector2([x, y]) => ActionValueParts {
                value_type: ActionValueType::Vector2.ffi_kind(),
                values: [*x, *y, 0.0, 0.0, 0.0, 0.0, 0.0],
                ..ActionValueParts::EMPTY
            },
            ActionValue::Vector3([x, y, z]) => ActionValueParts {
                value_type: ActionValueType::Vector3.ffi_kind(),
                values: [*x, *y, *z, 0.0, 0.0, 0.0, 0.0],
                ..ActionValueParts::EMPTY
            },
            ActionValue::Quaternion([x, y, z, w]) => ActionValueParts {
                value_type: ActionValueType::Quaternion.ffi_kind(),
                values: [*x, *y, *z, *w, 0.0, 0.0, 0.0],
                ..ActionValueParts::EMPTY
            },
            ActionValue::Pose { position, rotation } => ActionValueParts {
                value_type: ActionValueType::Pose.ffi_kind(),
                values: [
                    position[0],
                    position[1],
                    position[2],
                    rotation[0],
                    rotation[1],
                    rotation[2],
                    rotation[3],
                ],
                ..ActionValueParts::EMPTY
            },
            ActionValue::Custom {
                type_id,
                schema_hash,
                actuated,
                actuation_amount: _,
                bytes,
            } => ActionValueParts {
                value_type: 255,
                values: [0.0; 7],
                custom_type_id: *type_id,
                custom_schema_hash: *schema_hash,
                custom_actuated: u8::from(*actuated),
                payload: bytes.as_slice(),
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ActionValueParts<'a> {
    pub value_type: u8,
    pub values: [f32; 7],
    pub custom_type_id: u64,
    pub custom_schema_hash: u64,
    pub custom_actuated: u8,
    pub payload: &'a [u8],
}

impl ActionValueParts<'static> {
    const EMPTY: Self = Self {
        value_type: 0,
        values: [0.0; 7],
        custom_type_id: 0,
        custom_schema_hash: 0,
        custom_actuated: 0,
        payload: &[],
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GamepadModel {
    Xbox,
    PlayStation,
    Switch,
    Generic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AccessibilityMode {
    None,
    HoldToTap,
    TapToHold,
    Toggle,
    AutoRepeat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ControlBindingKind {
    None,
    Button,
    Axis,
    Vector2,
}

impl ControlBindingKind {
    pub fn ffi_kind(self) -> u8 {
        match self {
            ControlBindingKind::None => 0,
            ControlBindingKind::Button => 1,
            ControlBindingKind::Axis => 2,
            ControlBindingKind::Vector2 => 3,
        }
    }
}

#[cfg(test)]
#[path = "tests/types/mod.rs"]
mod tests;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum GamepadStick {
    Left,
    Right,
}
