//! Named effect parameters and per-instance overrides.
//!
//! An effect declares parameters with defaults; any [`ParticleValue::Binding`](crate::value::ParticleValue)
//! or [`ParticleColor::Binding`](crate::value::color::ParticleColor) anywhere in the
//! effect reads the parameter's current value; each emitter instance can
//! override any declared parameter without touching the shared asset. This is
//! the user-parameter model of Niagara and Unity's VFX Graph exposed
//! properties, and keeps the asset itself opaque to scripts.
//!
//! ```toml
//! [[parameters]]
//! name = "intensity"
//! default = { float = 1.0 }
//!
//! [[parameters]]
//! name = "tint"
//! default = { color = { r = 1.0, g = 0.5, b = 0.2, a = 1.0 } }
//! ```
//!
//! Parameters are addressed by name or by [`ParticleParameter`], a stable 64-bit
//! FNV-1a hash of the name that scripts can cache.

use acacia_core::Vector4;
use acacia_value::{Value, ValueShape};
use serde::{Deserialize, Serialize};

/// Whether `shape` is supported by VFX parameter declarations and bindings.
pub(crate) const fn is_parameter_shape(shape: ValueShape) -> bool {
    matches!(
        shape,
        ValueShape::Bool
            | ValueShape::Int
            | ValueShape::Float
            | ValueShape::Vec2
            | ValueShape::Vec3
            | ValueShape::Color
    )
}

/// Whether `value` has a supported VFX parameter shape with finite `f32`/`i32` scalars.
pub(crate) fn is_valid_parameter_value(value: &Value) -> bool {
    if !is_parameter_shape(value.shape()) || !value.is_finite() {
        return false;
    }
    match value {
        Value::Float(v) => (*v as f32).is_finite(),
        Value::Int(i) => i32::try_from(*i).is_ok(),
        _ => true,
    }
}

/// Whether a parameter of `shape` can drive a simulation field of `components` floats.
pub(crate) const fn binds_to(shape: ValueShape, components: usize) -> bool {
    match shape {
        ValueShape::Float | ValueShape::Int | ValueShape::Bool => components == 1,
        ValueShape::Vec2 => components == 2,
        ValueShape::Vec3 => components == 3,
        ValueShape::Color => components == 4,
        _ => false,
    }
}

/// Packs `value` into four shader uniform floats (the first `components` carry the data).
pub(crate) fn value_to_vec4(value: &Value) -> Vector4 {
    match value {
        Value::Float(v) => Vector4::new(*v as f32, 0.0, 0.0, 0.0),
        Value::Int(i) => Vector4::new(*i as f32, 0.0, 0.0, 0.0),
        Value::Bool(b) => Vector4::new(if *b { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0),
        Value::Vec2(v) => Vector4::new(v.x, v.y, 0.0, 0.0),
        Value::Vec3(v) => Vector4::new(v.x, v.y, v.z, 0.0),
        Value::Color(c) => Vector4::new(c.r(), c.g(), c.b(), c.a()),
        _ => Vector4::ZERO,
    }
}

/// A stable identifier for a parameter name: the 64-bit FNV-1a hash of its
/// UTF-8 bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ParticleParameter(u64);

impl ParticleParameter {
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
    pub const fn value(self) -> u64 {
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
    /// The value used when an instance does not override it. Its shape is the
    /// parameter's shape.
    pub default: Value,
}

impl ParameterDecl {
    /// Declare a parameter.
    pub fn new(name: impl Into<String>, default: Value) -> Self {
        Self {
            name: name.into(),
            default,
        }
    }

    /// The parameter's id.
    pub fn id(&self) -> ParticleParameter {
        ParticleParameter::from_name(&self.name)
    }

    /// The parameter's value shape.
    pub fn shape(&self) -> ValueShape {
        self.default.shape()
    }
}

/// Per-instance parameter values overriding an effect's defaults.
///
/// Keyed by [`ParticleParameter`] so overrides authored on a node survive even if its
/// effect is replaced or not yet loaded; unused overrides are simply ignored.
///
/// ```toml
/// parameters = [{ name = "intensity", value = { float = 2.0 } }]
/// ```
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ParticleParameterOverrides {
    entries: Vec<(ParticleParameter, String, Value)>,
}

/// One serialized override.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct OverrideEntry {
    name: String,
    value: Value,
}

impl Serialize for ParticleParameterOverrides {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeSeq;
        let mut seq = serializer.serialize_seq(Some(self.entries.len()))?;
        for (_, name, value) in &self.entries {
            seq.serialize_element(&OverrideEntry {
                name: name.clone(),
                value: value.clone(),
            })?;
        }
        seq.end()
    }
}

impl<'de> Deserialize<'de> for ParticleParameterOverrides {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::Error;
        let mut overrides = Self::new();
        for entry in Vec::<OverrideEntry>::deserialize(deserializer)? {
            if !is_parameter_shape(entry.value.shape()) {
                return Err(D::Error::custom(format!(
                    "unsupported particle parameter value shape `{}`",
                    entry.value.shape().as_str()
                )));
            }
            overrides.set(&entry.name, entry.value);
        }
        Ok(overrides)
    }
}

impl ParticleParameterOverrides {
    /// No overrides.
    pub const fn new() -> Self {
        Self { entries: Vec::new() }
    }

    /// Override `name` with `value`, replacing any earlier override.
    pub fn set(&mut self, name: &str, value: Value) {
        let id = ParticleParameter::from_name(name);
        match self.entries.iter_mut().find(|(entry, _, _)| *entry == id) {
            Some(entry) => entry.2 = value,
            None => self.entries.push((id, name.to_owned(), value)),
        }
    }

    /// The override for `id`, if any.
    pub fn get(&self, id: ParticleParameter) -> Option<Value> {
        self.entries
            .iter()
            .find(|(entry, _, _)| *entry == id)
            .map(|(_, _, value)| value.clone())
    }

    /// Remove the override for `id`. Returns whether there was one.
    pub fn remove(&mut self, id: ParticleParameter) -> bool {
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
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Value)> {
        self.entries.iter().map(|(_, name, value)| (name.as_str(), value))
    }
}

/// Read-only view of the named parameters a particle system runs with: the
/// values its [`ParticleEffect`](crate::ParticleEffect) declares, overridden
/// per instance.
#[derive(Debug, Clone, Copy)]
pub struct ParticleParameters<'a> {
    overrides: &'a ParticleParameterOverrides,
    declared: &'a [ParameterDecl],
}

impl<'a> ParticleParameters<'a> {
    pub(crate) const fn new(overrides: &'a ParticleParameterOverrides, declared: &'a [ParameterDecl]) -> Self {
        Self { overrides, declared }
    }

    /// Whether the effect declares parameter `name`. `false` until the effect
    /// has loaded.
    pub fn has(&self, name: &str) -> bool {
        self.declared.iter().any(|decl| decl.name == name)
    }

    /// The value parameter `name` runs with: this instance's override when it
    /// applies, else the effect's default. `None` when the effect does not
    /// declare `name`, or has not loaded yet.
    pub fn get(&self, name: &str) -> Option<Value> {
        let decl = self.declared.iter().find(|decl| decl.name == name)?;
        Some(
            self.overrides
                .get(decl.id())
                .filter(|value| value.shape() == decl.shape() && is_valid_parameter_value(value))
                .unwrap_or_else(|| decl.default.clone()),
        )
    }
}

/// Mutable view of the named parameters a particle system runs with: the
/// values its [`ParticleEffect`](crate::ParticleEffect) declares, overridden
/// per instance.
#[derive(Debug)]
pub struct ParticleParametersMut<'a> {
    overrides: &'a mut ParticleParameterOverrides,
    declared: &'a [ParameterDecl],
    override_warned: &'a mut bool,
}

impl<'a> ParticleParametersMut<'a> {
    pub(crate) fn new(
        overrides: &'a mut ParticleParameterOverrides,
        declared: &'a [ParameterDecl],
        override_warned: &'a mut bool,
    ) -> Self {
        Self {
            overrides,
            declared,
            override_warned,
        }
    }

    /// Whether the effect declares parameter `name`. `false` until the effect
    /// has loaded.
    pub fn has(&self, name: &str) -> bool {
        self.declared.iter().any(|decl| decl.name == name)
    }

    /// The value parameter `name` runs with: this instance's override when it
    /// applies, else the effect's default. `None` when the effect does not
    /// declare `name`, or has not loaded yet.
    pub fn get(&self, name: &str) -> Option<Value> {
        let decl = self.declared.iter().find(|decl| decl.name == name)?;
        Some(
            self.overrides
                .get(decl.id())
                .filter(|value| value.shape() == decl.shape() && is_valid_parameter_value(value))
                .unwrap_or_else(|| decl.default.clone()),
        )
    }

    /// Override the effect parameter `name` for this instance. The value must
    /// have the declared type; an override the effect does not declare with
    /// that type is ignored with a warning.
    pub fn set(&mut self, name: &str, value: Value) {
        self.overrides.set(name, value);
        *self.override_warned = false;
    }

    /// Drop this instance's override of `name`, so the effect's default
    /// applies again. Returns whether there was one.
    pub fn reset(&mut self, name: &str) -> bool {
        self.overrides.remove(ParticleParameter::from_name(name))
    }

    /// Drop every override on this instance, so every parameter reads its
    /// effect default again.
    pub fn clear(&mut self) {
        self.overrides.clear();
        *self.override_warned = false;
    }
}

/// Why an instance override was not applied.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum OverrideIssue {
    /// The effect declares no parameter with this name.
    Undeclared(String),
    /// The override's shape differs from the declaration's.
    TypeMismatch {
        name: String,
        declared: ValueShape,
        given: ValueShape,
    },
    /// The override holds a non-finite or out-of-range scalar.
    NonFinite(String),
}

/// Resolve the current value of every declared parameter, in declaration
/// order: the instance override when it is valid, else the default. Returns
/// the values and every override that was ignored.
pub(crate) fn resolve_parameters(
    decls: &[ParameterDecl],
    overrides: &ParticleParameterOverrides,
    out: &mut Vec<Vector4>,
) -> Vec<OverrideIssue> {
    out.clear();
    let mut issues = Vec::new();
    for decl in decls {
        let value = match overrides.get(decl.id()) {
            Some(value) if value.shape() != decl.shape() => {
                issues.push(OverrideIssue::TypeMismatch {
                    name: decl.name.clone(),
                    declared: decl.shape(),
                    given: value.shape(),
                });
                &decl.default
            }
            Some(value) if !is_valid_parameter_value(&value) => {
                issues.push(OverrideIssue::NonFinite(decl.name.clone()));
                &decl.default
            }
            Some(value) => {
                out.push(value_to_vec4(&value));
                continue;
            }
            None => &decl.default,
        };
        out.push(value_to_vec4(value));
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
