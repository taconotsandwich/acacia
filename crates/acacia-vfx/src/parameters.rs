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
//! Scripts address a parameter by [`ParticleParameter`], the key made from its
//! name. A colour is linear RGBA in the effect file, in an override and in the
//! simulation; only the script call that takes a [`Color`] converts.

use std::sync::Arc;

use acacia_core::{Color, Vector2, Vector3, Vector4};
use acacia_value::ValueShape;
use serde::{Deserialize, Serialize};

use crate::error::ParticleSystemError;

/// The value of an effect parameter: a default its effect declares, or an
/// override one particle system stores.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ParameterValue {
    Bool(bool),
    Int(i32),
    Float(f32),
    #[serde(rename = "vec2")]
    Vector2(Vector2),
    #[serde(rename = "vec3")]
    Vector3(Vector3),
    /// Linear RGBA; a channel above `1` is an HDR colour.
    #[serde(with = "linear_rgba")]
    Color(Vector4),
}

/// A linear colour in an effect file: a table of its `r`, `g`, `b` and `a`.
mod linear_rgba {
    use acacia_core::Vector4;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    #[derive(Serialize, Deserialize)]
    struct LinearRgba {
        r: f32,
        g: f32,
        b: f32,
        a: f32,
    }

    pub(super) fn serialize<S: Serializer>(color: &Vector4, serializer: S) -> Result<S::Ok, S::Error> {
        LinearRgba {
            r: color.x,
            g: color.y,
            b: color.z,
            a: color.w,
        }
        .serialize(serializer)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vector4, D::Error> {
        let LinearRgba { r, g, b, a } = LinearRgba::deserialize(deserializer)?;
        Ok(Vector4::new(r, g, b, a))
    }
}

impl ParameterValue {
    /// The value's shape.
    pub const fn shape(&self) -> ValueShape {
        match self {
            Self::Bool(_) => ValueShape::Bool,
            Self::Int(_) => ValueShape::Int,
            Self::Float(_) => ValueShape::Float,
            Self::Vector2(_) => ValueShape::Vec2,
            Self::Vector3(_) => ValueShape::Vec3,
            Self::Color(_) => ValueShape::Color,
        }
    }

    /// Whether every number in the value is finite.
    pub fn is_finite(&self) -> bool {
        match self {
            Self::Bool(_) | Self::Int(_) => true,
            Self::Float(value) => value.is_finite(),
            Self::Vector2(value) => value.is_finite(),
            Self::Vector3(value) => value.is_finite(),
            Self::Color(value) => value.is_finite(),
        }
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
pub(crate) fn value_to_vec4(value: ParameterValue) -> Vector4 {
    match value {
        ParameterValue::Float(v) => Vector4::new(v, 0.0, 0.0, 0.0),
        ParameterValue::Int(i) => Vector4::new(i as f32, 0.0, 0.0, 0.0),
        ParameterValue::Bool(b) => Vector4::new(if b { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0),
        ParameterValue::Vector2(v) => Vector4::new(v.x, v.y, 0.0, 0.0),
        ParameterValue::Vector3(v) => Vector4::new(v.x, v.y, v.z, 0.0),
        ParameterValue::Color(c) => c,
    }
}

/// Names one parameter of an effect.
///
/// Keep the key of a parameter set every frame: making it copies the name,
/// using it copies nothing.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ParticleParameter(Arc<str>);

impl ParticleParameter {
    /// The key of the parameter `name`.
    pub fn new(name: &str) -> Self {
        Self(Arc::from(name))
    }

    /// The parameter's name as the effect declares it.
    pub fn name(&self) -> &str {
        &self.0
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

    /// The parameter's value shape.
    pub fn shape(&self) -> ValueShape {
        self.default.shape()
    }
}

/// Per-instance parameter values overriding an effect's defaults.
///
/// Keyed by name so overrides authored on a node survive even if its
/// effect is replaced or not yet loaded; unused overrides are simply ignored.
///
/// ```toml
/// parameters = [{ name = "intensity", value = { float = 2.0 } }]
/// ```
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "Vec<OverrideEntry>")]
pub struct ParticleParameterOverrides(Vec<OverrideEntry>);

/// One override, as it is stored and saved.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct OverrideEntry {
    name: String,
    value: ParameterValue,
}

impl From<Vec<OverrideEntry>> for ParticleParameterOverrides {
    /// The last entry of a name wins.
    fn from(entries: Vec<OverrideEntry>) -> Self {
        let mut overrides = Self::new();
        for entry in entries {
            overrides.set(&entry.name, entry.value);
        }
        overrides
    }
}

impl ParticleParameterOverrides {
    /// No overrides.
    pub const fn new() -> Self {
        Self(Vec::new())
    }

    /// Override `name` with `value`, replacing any earlier override.
    pub fn set(&mut self, name: &str, value: ParameterValue) {
        match self.0.iter_mut().find(|entry| entry.name == name) {
            Some(entry) => entry.value = value,
            None => self.0.push(OverrideEntry {
                name: name.to_owned(),
                value,
            }),
        }
    }

    /// The override of `name`, if any.
    pub fn get(&self, name: &str) -> Option<ParameterValue> {
        self.0.iter().find(|entry| entry.name == name).map(|entry| entry.value)
    }

    /// Remove the override of `name`. Returns whether there was one.
    pub fn remove(&mut self, name: &str) -> bool {
        let before = self.0.len();
        self.0.retain(|entry| entry.name != name);
        self.0.len() != before
    }

    /// Remove every override.
    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// Whether no parameter is overridden.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Every override as `(name, value)`, in the order they were first set.
    pub fn iter(&self) -> impl Iterator<Item = (&str, ParameterValue)> {
        self.0.iter().map(|entry| (entry.name.as_str(), entry.value))
    }
}

fn is_declared(declared: &[ParameterDecl], name: &str) -> bool {
    declared.iter().any(|decl| decl.name == name)
}

/// The value parameter `name` runs with: the override when it applies, else
/// the declared default.
pub(crate) fn current_value(
    declared: &[ParameterDecl],
    overrides: &ParticleParameterOverrides,
    name: &str,
) -> Option<ParameterValue> {
    let decl = declared.iter().find(|decl| decl.name == name)?;
    Some(
        overrides
            .get(name)
            .filter(|value| value.shape() == decl.shape() && value.is_finite())
            .unwrap_or(decl.default),
    )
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

    /// Whether the effect declares `parameter`. `false` until the effect has
    /// loaded.
    pub fn has(&self, parameter: &ParticleParameter) -> bool {
        is_declared(self.declared, parameter.name())
    }

    /// The value a float parameter runs with: this system's override when it
    /// applies, else the effect's default. `None` when the effect declares no
    /// such parameter of that type, or has not loaded yet.
    pub fn get_float(&self, parameter: &ParticleParameter) -> Option<f32> {
        match self.value(parameter)? {
            ParameterValue::Float(value) => Some(value),
            _ => None,
        }
    }

    /// The value an int parameter runs with, as [`get_float`](Self::get_float) does.
    pub fn get_int(&self, parameter: &ParticleParameter) -> Option<i32> {
        match self.value(parameter)? {
            ParameterValue::Int(value) => Some(value),
            _ => None,
        }
    }

    /// The value a bool parameter runs with, as [`get_float`](Self::get_float) does.
    pub fn get_bool(&self, parameter: &ParticleParameter) -> Option<bool> {
        match self.value(parameter)? {
            ParameterValue::Bool(value) => Some(value),
            _ => None,
        }
    }

    /// The value a `Vector2` parameter runs with, as [`get_float`](Self::get_float) does.
    pub fn get_vector2(&self, parameter: &ParticleParameter) -> Option<Vector2> {
        match self.value(parameter)? {
            ParameterValue::Vector2(value) => Some(value),
            _ => None,
        }
    }

    /// The value a `Vector3` parameter runs with, as [`get_float`](Self::get_float) does.
    pub fn get_vector3(&self, parameter: &ParticleParameter) -> Option<Vector3> {
        match self.value(parameter)? {
            ParameterValue::Vector3(value) => Some(value),
            _ => None,
        }
    }

    /// The linear RGBA value a color parameter runs with, as
    /// [`get_float`](Self::get_float) does. A channel above `1` is an HDR
    /// color.
    pub fn get_color(&self, parameter: &ParticleParameter) -> Option<Vector4> {
        match self.value(parameter)? {
            ParameterValue::Color(value) => Some(value),
            _ => None,
        }
    }

    fn value(&self, parameter: &ParticleParameter) -> Option<ParameterValue> {
        current_value(self.declared, self.overrides, parameter.name())
    }
}

/// Mutable view of the named parameters a particle system runs with: the
/// values its [`ParticleEffect`](crate::ParticleEffect) declares, overridden
/// per instance.
///
/// A setter stores an override on this system only. An override whose type
/// differs from the declared one is ignored with a warning, and an override
/// of a name the effect does not declare waits until an effect that declares
/// it loads.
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

    /// Whether the effect declares `parameter`. `false` until the effect has
    /// loaded.
    pub fn has(&self, parameter: &ParticleParameter) -> bool {
        is_declared(self.declared, parameter.name())
    }

    /// The value a float parameter runs with: this system's override when it
    /// applies, else the effect's default. `None` when the effect declares no
    /// such parameter of that type, or has not loaded yet.
    pub fn get_float(&self, parameter: &ParticleParameter) -> Option<f32> {
        match self.value(parameter)? {
            ParameterValue::Float(value) => Some(value),
            _ => None,
        }
    }

    /// The value an int parameter runs with, as [`get_float`](Self::get_float) does.
    pub fn get_int(&self, parameter: &ParticleParameter) -> Option<i32> {
        match self.value(parameter)? {
            ParameterValue::Int(value) => Some(value),
            _ => None,
        }
    }

    /// The value a bool parameter runs with, as [`get_float`](Self::get_float) does.
    pub fn get_bool(&self, parameter: &ParticleParameter) -> Option<bool> {
        match self.value(parameter)? {
            ParameterValue::Bool(value) => Some(value),
            _ => None,
        }
    }

    /// The value a `Vector2` parameter runs with, as [`get_float`](Self::get_float) does.
    pub fn get_vector2(&self, parameter: &ParticleParameter) -> Option<Vector2> {
        match self.value(parameter)? {
            ParameterValue::Vector2(value) => Some(value),
            _ => None,
        }
    }

    /// The value a `Vector3` parameter runs with, as [`get_float`](Self::get_float) does.
    pub fn get_vector3(&self, parameter: &ParticleParameter) -> Option<Vector3> {
        match self.value(parameter)? {
            ParameterValue::Vector3(value) => Some(value),
            _ => None,
        }
    }

    /// The linear RGBA value a color parameter runs with, as
    /// [`get_float`](Self::get_float) does. A channel above `1` is an HDR
    /// color.
    pub fn get_color(&self, parameter: &ParticleParameter) -> Option<Vector4> {
        match self.value(parameter)? {
            ParameterValue::Color(value) => Some(value),
            _ => None,
        }
    }

    fn value(&self, parameter: &ParticleParameter) -> Option<ParameterValue> {
        current_value(self.declared, self.overrides, parameter.name())
    }

    /// Override a float parameter. Refuses a value that is not finite.
    pub fn set_float(&mut self, parameter: &ParticleParameter, value: f32) -> Result<(), ParticleSystemError> {
        self.set(parameter, ParameterValue::Float(value))
    }

    /// Override an int parameter.
    pub fn set_int(&mut self, parameter: &ParticleParameter, value: i32) {
        self.store(parameter.name(), ParameterValue::Int(value));
    }

    /// Override a bool parameter.
    pub fn set_bool(&mut self, parameter: &ParticleParameter, value: bool) {
        self.store(parameter.name(), ParameterValue::Bool(value));
    }

    /// Override a `Vector2` parameter. Refuses a value that is not finite.
    pub fn set_vector2(&mut self, parameter: &ParticleParameter, value: Vector2) -> Result<(), ParticleSystemError> {
        self.set(parameter, ParameterValue::Vector2(value))
    }

    /// Override a `Vector3` parameter. Refuses a value that is not finite.
    pub fn set_vector3(&mut self, parameter: &ParticleParameter, value: Vector3) -> Result<(), ParticleSystemError> {
        self.set(parameter, ParameterValue::Vector3(value))
    }

    /// Override a color parameter with an sRGB color, which is converted to
    /// the linear value the effect reads.
    pub fn set_color(&mut self, parameter: &ParticleParameter, value: Color) {
        self.store(parameter.name(), ParameterValue::Color(value.to_linear()));
    }

    /// Override a color parameter with a linear RGBA value; a channel above
    /// `1` is an HDR color. Refuses a value that is not finite.
    pub fn set_color_linear(
        &mut self,
        parameter: &ParticleParameter,
        value: Vector4,
    ) -> Result<(), ParticleSystemError> {
        self.set(parameter, ParameterValue::Color(value))
    }

    /// Drop this system's override of `parameter`, so the effect's default
    /// applies again. Returns whether there was one.
    pub fn reset(&mut self, parameter: &ParticleParameter) -> bool {
        self.overrides.remove(parameter.name())
    }

    /// Drop every override on this system, so every parameter reads its
    /// effect default again.
    pub fn clear(&mut self) {
        self.overrides.clear();
        *self.override_warned = false;
    }

    fn set(&mut self, parameter: &ParticleParameter, value: ParameterValue) -> Result<(), ParticleSystemError> {
        if !value.is_finite() {
            return Err(ParticleSystemError::ParameterNotFinite);
        }
        self.store(parameter.name(), value);
        Ok(())
    }

    pub(crate) fn store(&mut self, name: &str, value: ParameterValue) {
        self.overrides.set(name, value);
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
    /// The override holds a number that is not finite.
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
        let value = match overrides.get(&decl.name) {
            Some(value) if value.shape() != decl.shape() => {
                issues.push(OverrideIssue::TypeMismatch {
                    name: decl.name.clone(),
                    declared: decl.shape(),
                    given: value.shape(),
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
        out.push(value_to_vec4(value));
    }
    for (name, _) in overrides.iter() {
        if !is_declared(decls, name) {
            issues.push(OverrideIssue::Undeclared(name.to_owned()));
        }
    }
    issues
}

#[cfg(test)]
#[path = "tests/parameters/mod.rs"]
mod tests;
