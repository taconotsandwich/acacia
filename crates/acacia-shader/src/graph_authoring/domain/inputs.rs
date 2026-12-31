use acacia_graph::{GraphValue, PortDescriptor};

use super::Keys;
use super::builders::{input, key_ref};

pub(super) struct Input<'a> {
    name: &'a str,
    ty: &'a str,
    default: Option<GraphValue>,
}

impl<'a> Input<'a> {
    pub(super) fn required(name: &'a str, ty: &'a str) -> Self {
        Self {
            name,
            ty,
            default: None,
        }
    }

    pub(super) fn scalar(name: &'a str, value: f64) -> Self {
        Self {
            name,
            ty: Keys::TYPE_FLOAT,
            default: Some(GraphValue::F64(value)),
        }
    }

    pub(super) fn boolean(name: &'a str, value: bool) -> Self {
        Self {
            name,
            ty: Keys::TYPE_BOOL,
            default: Some(GraphValue::Bool(value)),
        }
    }

    pub(super) fn vec2(name: &'a str, value: [f64; 2]) -> Self {
        Self {
            name,
            ty: Keys::TYPE_VEC2,
            default: Some(GraphValue::Vec2(value)),
        }
    }

    pub(super) fn vec3(name: &'a str, value: [f64; 3]) -> Self {
        Self {
            name,
            ty: Keys::TYPE_VEC3,
            default: Some(GraphValue::Vec3(value)),
        }
    }

    pub(super) fn uv() -> Self {
        Self {
            name: "UV",
            ty: Keys::TYPE_VEC2,
            default: Some(GraphValue::Enum(key_ref(Keys::DEFAULT_UV0).key)),
        }
    }

    pub(super) fn port(&self, key: &str) -> PortDescriptor {
        PortDescriptor {
            default_value: self.default.clone(),
            ..input(key, self.name, self.ty)
        }
    }
}
