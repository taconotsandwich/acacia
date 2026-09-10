use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct ShaderEntryInterface {
    pub inputs: Vec<ShaderLocationIo>,
    pub outputs: Vec<ShaderLocationIo>,
    pub writes_point_size: bool,
    pub writes_frag_depth: bool,
    pub input_built_in_components: u32,
    pub output_built_in_components: u32,
    pub dual_source_blending: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShaderLocationIo {
    pub location: u32,
    pub blend_src: Option<u32>,
    pub ty: ShaderNumericType,
    pub interpolation: Option<ShaderInterpolation>,
    pub sampling: Option<ShaderSampling>,
    pub per_primitive: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShaderNumericType {
    pub scalar: ShaderScalar,
    pub components: u8,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShaderScalarKind {
    Float,
    Sint,
    Uint,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShaderScalar {
    pub kind: ShaderScalarKind,
    pub width: u8,
}

impl ShaderScalar {
    pub const F32: Self = Self {
        kind: ShaderScalarKind::Float,
        width: 4,
    };
    pub const I32: Self = Self {
        kind: ShaderScalarKind::Sint,
        width: 4,
    };
    pub const U32: Self = Self {
        kind: ShaderScalarKind::Uint,
        width: 4,
    };
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShaderInterpolation {
    Perspective,
    Linear,
    Flat,
    PerVertex,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShaderSampling {
    Center,
    Centroid,
    Sample,
    First,
    Either,
}

#[cfg(any(feature = "authoring", test))]
#[path = "shader_interfaces/authoring.rs"]
pub(super) mod authoring;
