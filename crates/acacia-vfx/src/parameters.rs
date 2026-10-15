//! Named effect parameters: declared on the asset, overridden per instance.
//!
//! An effect declares the knobs it exposes (`[[parameters]]`), each with a
//! type and a default. A [`ParticleValue::Binding`](crate::value::ParticleValue)
//! or [`ParticleColor::Binding`](crate::value::ParticleColor) anywhere in the
//! effect reads the parameter's current value; each emitter instance can
//! override any declared parameter without touching the shared asset. This is
//! the user-parameter model of Niagara and Unity's VFX Graph exposed
//! properties, and keeps the asset itself opaque to scripts.
//!
//! ```toml
//! [[parameters]]
//! name = "intensity"
//! default = { type = "Float", value = 1.0 }
//!
//! [[parameters]]
//! name = "tint"
//! default = { type = "Color", value = [1.0, 0.5, 0.2, 1.0] }
//! ```
//!
//! Parameters are addressed by name or by [`ParameterId`], a stable 64-bit
//! FNV-1a hash of the name that scripts can cache.

use glam::{Vec2, Vec3, Vec4};
use serde::{Deserialize, Serialize};

/// A parameter's value, tagged with its type.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value")]
#[non_exhaustive]
pub enum ParameterValue {
    /// A number.
    Float(f32),
    /// A whole number (bound into numeric values as `f32`).
    Int(i32),
    /// A flag (bound into numeric values as `0` or `1`).
    Bool(bool),
    /// A 2-vector.
    Vec2(Vec2),
    /// A 3-vector.
    Vec3(Vec3),
    /// A linear RGBA color.
    Color(Vec4),
}

impl ParameterValue {
    /// The value's type.
    pub fn kind(&self) -> ParameterKind {
        match self {
            Self::Float(_) => ParameterKind::Float,
            Self::Int(_) => ParameterKind::Int,
            Self::Bool(_) => ParameterKind::Bool,
            Self::Vec2(_) => ParameterKind::Vec2,
            Self::Vec3(_) => ParameterKind::Vec3,
            Self::Color(_) => ParameterKind::Color,
        }
    }

    /// The value packed into four floats, the form bindings read.
    pub(crate) fn to_vec4(self) -> Vec4 {
        match self {
            Self::Float(value) => Vec4::new(value, 0.0, 0.0, 0.0),
            Self::Int(value) => Vec4::new(value as f32, 0.0, 0.0, 0.0),
            Self::Bool(value) => Vec4::new(f32::from(u8::from(value)), 0.0, 0.0, 0.0),
            Self::Vec2(value) => value.extend(0.0).extend(0.0),
            Self::Vec3(value) => value.extend(0.0),
            Self::Color(value) => value,
        }
    }

    /// The value of type `kind` packed in `packed` (the inverse of
    /// packing): integers round to the nearest, flags are set when non-zero.
    pub(crate) fn from_packed(kind: ParameterKind, packed: Vec4) -> Self {
        match kind {
            ParameterKind::Float => Self::Float(packed.x),
            ParameterKind::Int => Self::Int(packed.x.round() as i32),
            ParameterKind::Bool => Self::Bool(packed.x != 0.0),
            ParameterKind::Vec2 => Self::Vec2(packed.truncate().truncate()),
            ParameterKind::Vec3 => Self::Vec3(packed.truncate()),
            ParameterKind::Color => Self::Color(packed),
        }
    }

    /// Whether every component is finite.
    pub(crate) fn is_finite(&self) -> bool {
        self.to_vec4().is_finite()
    }
}

/// The type of a [`ParameterValue`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum ParameterKind {
    /// [`ParameterValue::Float`].
    Float,
    /// [`ParameterValue::Int`].
    Int,
    /// [`ParameterValue::Bool`].
    Bool,
    /// [`ParameterValue::Vec2`].
    Vec2,
    /// [`ParameterValue::Vec3`].
    Vec3,
    /// [`ParameterValue::Color`].
    Color,
}

impl ParameterKind {
    /// Whether a value of this type can drive a value with `components`
    /// components: scalars from `Float`/`Int`/`Bool`, vectors from the vector
    /// of the same size, colors from `Color`.
    pub(crate) fn binds_to(self, components: usize) -> bool {
        match self {
            Self::Float | Self::Int | Self::Bool => components == 1,
            Self::Vec2 => components == 2,
            Self::Vec3 => components == 3,
            Self::Color => components == 4,
        }
    }
}

/// A stable identifier for a parameter name: the 64-bit FNV-1a hash of its
/// UTF-8 bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ParameterId(u64);

impl ParameterId {
    /// The id of `name`.
    pub const fn from_name(name: &str) -> Self {
        const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
        const PRIME: u64 = 0x0000_0100_0000_01b3;
        let bytes = name.as_bytes();
        let mut hash = OFFSET;
        let mut index = 0;
        while index < bytes.len() {
            hash ^= bytes[index] as u64;
            hash = hash.wrapping_mul(PRIME);
            index += 1;
        }
        Self(hash)
    }

    /// Wrap a raw id (for example one cached by a script).
    pub const fn from_raw(raw: u64) -> Self {
        Self(raw)
    }

    /// The raw 64-bit id.
    pub const fn raw(self) -> u64 {
        self.0
    }
}

/// One parameter an effect declares.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct ParameterDecl {
    /// The name bindings and scripts use.
    pub name: String,
    /// The value used when an instance does not override it. Its type is the
    /// parameter's type.
    pub default: ParameterValue,
}

impl ParameterDecl {
    /// Declare a parameter.
    pub fn new(name: impl Into<String>, default: ParameterValue) -> Self {
        Self {
            name: name.into(),
            default,
        }
    }

    /// The parameter's id.
    pub fn id(&self) -> ParameterId {
        ParameterId::from_name(&self.name)
    }

    /// The parameter's type.
    pub fn kind(&self) -> ParameterKind {
        self.default.kind()
    }
}

/// One instance's overrides of its effect's parameters.
///
/// Overrides are stored by name so they survive the effect being edited.
/// An override whose name the effect does not declare, or whose type does not
/// match the declaration, is ignored (the default is used and the emitter
/// warns once).
///
/// Serialized as an array of `{ name, type, value }` tables whose `value` is
/// the override packed into four floats, the way bindings read it (a scalar
/// or a flag in the first, a vector in the first two or three):
///
/// ```toml
/// parameters = [{ name = "intensity", type = "Float", value = [2.0, 0.0, 0.0, 0.0] }]
/// ```
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ParameterOverrides {
    entries: Vec<(ParameterId, String, ParameterValue)>,
}

/// One serialized override.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct OverrideEntry {
    name: String,
    #[serde(rename = "type")]
    kind: ParameterKind,
    value: [f32; 4],
}

impl Serialize for ParameterOverrides {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeSeq;
        let mut seq = serializer.serialize_seq(Some(self.entries.len()))?;
        for (_, name, value) in &self.entries {
            seq.serialize_element(&OverrideEntry {
                name: name.clone(),
                kind: value.kind(),
                value: value.to_vec4().to_array(),
            })?;
        }
        seq.end()
    }
}

impl<'de> Deserialize<'de> for ParameterOverrides {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let mut overrides = Self::new();
        for entry in Vec::<OverrideEntry>::deserialize(deserializer)? {
            let value = ParameterValue::from_packed(entry.kind, Vec4::from_array(entry.value));
            overrides.set(&entry.name, value);
        }
        Ok(overrides)
    }
}

impl ParameterOverrides {
    /// No overrides.
    pub const fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    /// Override `name` with `value`, replacing any earlier override.
    pub fn set(&mut self, name: &str, value: ParameterValue) {
        let id = ParameterId::from_name(name);
        match self.entries.iter_mut().find(|(entry, _, _)| *entry == id) {
            Some(entry) => entry.2 = value,
            None => self.entries.push((id, name.to_owned(), value)),
        }
    }

    /// The override for `id`, if any.
    pub fn get(&self, id: ParameterId) -> Option<ParameterValue> {
        self.entries
            .iter()
            .find(|(entry, _, _)| *entry == id)
            .map(|(_, _, value)| *value)
    }

    /// Remove the override for `id`. Returns whether there was one.
    pub fn remove(&mut self, id: ParameterId) -> bool {
        let before = self.entries.len();
        self.entries.retain(|(entry, _, _)| *entry != id);
        self.entries.len() != before
    }

    /// Remove every override.
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// Whether no parameter is overridden.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Every override as `(name, value)`, in the order they were first set.
    pub fn iter(&self) -> impl Iterator<Item = (&str, ParameterValue)> {
        self.entries
            .iter()
            .map(|(_, name, value)| (name.as_str(), *value))
    }
}

/// Why an instance override was not applied.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum OverrideIssue {
    /// The effect declares no parameter with this name.
    Undeclared(String),
    /// The override's type differs from the declaration's.
    TypeMismatch {
        name: String,
        declared: ParameterKind,
        given: ParameterKind,
    },
    /// The override holds a non-finite number.
    NonFinite(String),
}

/// Resolve the current value of every declared parameter, in declaration
/// order: the instance override when it is valid, else the default. Returns
/// the values and every override that was ignored.
pub(crate) fn resolve_parameters(
    decls: &[ParameterDecl],
    overrides: &ParameterOverrides,
    out: &mut Vec<Vec4>,
) -> Vec<OverrideIssue> {
    out.clear();
    let mut issues = Vec::new();
    for decl in decls {
        let value = match overrides.get(decl.id()) {
            Some(value) if value.kind() != decl.kind() => {
                issues.push(OverrideIssue::TypeMismatch {
                    name: decl.name.clone(),
                    declared: decl.kind(),
                    given: value.kind(),
                });
                decl.default
            }
            Some(value) if !value.is_finite() => {
                issues.push(OverrideIssue::NonFinite(decl.name.clone()));
                decl.default
            }
            Some(value) => value,
            None => decl.default,
        };
        out.push(value.to_vec4());
    }
    for (_, name, _) in &overrides.entries {
        if !decls.iter().any(|decl| decl.name == *name) {
            issues.push(OverrideIssue::Undeclared(name.clone()));
        }
    }
    issues
}

#[cfg(test)]
#[path = "tests/parameters/mod.rs"]
mod tests;
