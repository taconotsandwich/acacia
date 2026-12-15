use acacia_script_fields::authored_fields::{AuthoredFieldError, AuthoredScriptFields};
use alloc::string::{String, ToString};
use core::marker::PhantomData;
use linkme::distributed_slice;

use crate::fields::FieldValue;

/// Error returned when reading an authored script field from a [`GizmoTarget`].
#[derive(Clone, Debug, PartialEq)]
pub enum GizmoFieldError {
    Read(AuthoredFieldError),
    MissingField { node: String, field: String },
}

impl core::fmt::Display for GizmoFieldError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Read(source) => write!(f, "{source}"),
            Self::MissingField { node, field } => {
                write!(f, "Node '{node}' has no authored value for field '{field}'.")
            }
        }
    }
}

impl core::error::Error for GizmoFieldError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Read(source) => Some(source),
            Self::MissingField { .. } => None,
        }
    }
}

/// The selection states a gizmo drawer runs in, and the one it is called for.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GizmoType(u8);

impl GizmoType {
    pub const SELECTED: Self = Self(1);
    pub const NOT_SELECTED: Self = Self(2);
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }
}

impl core::ops::BitOr for GizmoType {
    type Output = Self;
    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

/// Authored data supplied by an editor image, without a game instance.
#[doc(hidden)]
#[derive(Clone, Copy, Debug)]
pub struct GizmoInput<'a> {
    pub node: &'a str,
    pub position: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
    pub fields: &'a AuthoredScriptFields,
}

/// A read-only view of one node's authored values. `T` is an editor-local
/// marker for the component id; no game type is constructed or loaded.
#[derive(Clone, Copy, Debug)]
pub struct GizmoTarget<'a, T> {
    input: GizmoInput<'a>,
    component: PhantomData<fn() -> T>,
}

impl<'a, T> GizmoTarget<'a, T> {
    #[doc(hidden)]
    pub fn from_input(input: GizmoInput<'a>) -> Self {
        Self {
            input,
            component: PhantomData,
        }
    }
    pub fn node(&self) -> &str {
        self.input.node
    }
    pub fn position(&self) -> [f32; 3] {
        self.input.position
    }
    pub fn rotation(&self) -> [f32; 4] {
        self.input.rotation
    }
    pub fn scale(&self) -> [f32; 3] {
        self.input.scale
    }

    pub fn get<V: FieldValue>(&self, field: &str) -> Result<V, GizmoFieldError> {
        V::read_authored(self.input.fields, field)
            .map_err(GizmoFieldError::Read)?
            .ok_or_else(|| GizmoFieldError::MissingField {
                node: self.node().to_string(),
                field: field.to_string(),
            })
    }
}

#[doc(hidden)]
pub struct EditorGizmoCallback {
    pub plugin: &'static str,
    pub type_name: &'static str,
    pub method: &'static str,
    pub invoke: fn(GizmoInput<'_>, GizmoType),
}

#[distributed_slice]
#[doc(hidden)]
pub static EDITOR_GIZMO_CALLBACKS: [EditorGizmoCallback] = [..];
