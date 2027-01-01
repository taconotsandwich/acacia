use core::fmt;

use alloc::vec;
use alloc::vec::Vec;
use serde::{Deserialize, Serialize};

/// Preferred GPU hardware class when multiple adapters are available.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DevicePreference {
    #[default]
    Auto,
    Performance,
    Efficiency,
}

impl DevicePreference {
    /// Lowercase manifest/config string representation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Performance => "performance",
            Self::Efficiency => "efficiency",
        }
    }
}

/// Policy controlling whether software (CPU) graphics adapters are accepted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SoftwareAdapterPolicy {
    #[default]
    Forbid,
    Require,
    /// Either class: hardware ranks first, software is the fallback.
    Allow,
}

impl SoftwareAdapterPolicy {
    /// Lowercase manifest/config string representation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Forbid => "forbid",
            Self::Require => "require",
            Self::Allow => "allow",
        }
    }
}

/// Which linked graphics backend opens the application's graphics device.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GraphicsBackendPreference {
    /// The target's native backend: Metal on macOS, Vulkan via ash on Linux
    /// and Windows.
    #[default]
    Native,
    /// The portable wgpu wrapper.
    Wgpu,
}

impl GraphicsBackendPreference {
    pub const ALL: [Self; 2] = [Self::Native, Self::Wgpu];

    /// Canonical lowercase configuration/environment token.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Native => "native",
            Self::Wgpu => "wgpu",
        }
    }
}

impl fmt::Display for GraphicsBackendPreference {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name())
    }
}

/// Concrete compiled shader / RHI backend target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ShaderBackend {
    Wgpu,
    Metal,
    Ash,
}

impl ShaderBackend {
    pub const ALL: &'static [Self] = &[Self::Wgpu, Self::Metal, Self::Ash];

    /// Canonical lowercase backend name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Wgpu => "wgpu",
            Self::Metal => "metal",
            Self::Ash => "ash",
        }
    }

    /// Native backend `acacia-gpu` links for `target_os` when its `wgpu` feature
    /// is off, matching player rules in `acacia-build`.
    #[must_use]
    pub fn native_for_target_os(target_os: &str) -> Self {
        match target_os {
            "macos" => Self::Metal,
            "linux" | "windows" => Self::Ash,
            _ => Self::Wgpu,
        }
    }

    /// Backends a tool built for `target_os` links: `wgpu` alongside the native
    /// backend so users can pick either at launch.
    #[must_use]
    pub fn tool_backends_for_target_os(target_os: &str) -> Vec<Self> {
        match Self::native_for_target_os(target_os) {
            Self::Wgpu => vec![Self::Wgpu],
            native => vec![native, Self::Wgpu],
        }
    }
}

impl fmt::Display for ShaderBackend {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name())
    }
}

/// Transform gizmo manipulation tool shown in editor viewports.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GizmoTool {
    #[default]
    Move = 0,
    Rotate = 1,
    Scale = 2,
    Universal = 3,
    Rect = 4,
}

/// Reference coordinate space for transform manipulation handles.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TransformSpace {
    #[default]
    Global = 0,
    Local = 1,
}

/// Pivot origin mode for multi-selection transform manipulation handles.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GizmoPivotMode {
    #[default]
    Pivot = 0,
    Center = 1,
}

/// Nearest-neighbor or linear texel / mipmap filtering mode.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum FilterMode {
    #[default]
    Nearest = 0,
    Linear = 1,
}

impl FilterMode {
    /// Decode a FFI/binary `u8` tag (`0` = `Nearest`, `1` = `Linear`).
    #[must_use]
    pub(crate) const fn from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::Nearest),
            1 => Some(Self::Linear),
            _ => None,
        }
    }

    /// Lowercase config/manifest string representation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Nearest => "nearest",
            Self::Linear => "linear",
        }
    }
}

/// Sampler wrap / addressing mode for UV coordinates outside `[0, 1]`.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum TextureWrapMode {
    #[default]
    Repeat = 0,
    Clamp = 1,
    Mirror = 2,
}

impl TextureWrapMode {
    /// Decode a FFI/binary `u8` tag (`0` = `Repeat`, `1` = `Clamp`, `2` = `Mirror`).
    #[must_use]
    pub(crate) const fn from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::Repeat),
            1 => Some(Self::Clamp),
            2 => Some(Self::Mirror),
            _ => None,
        }
    }

    /// Lowercase config/manifest string representation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Repeat => "repeat",
            Self::Clamp => "clamp",
            Self::Mirror => "mirror",
        }
    }
}

/// Colour space classification of texture texels for upload and compression.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextureColorSpace {
    #[default]
    Srgb,
    Linear,
}

/// Comparison function used by depth, stencil, and comparison samplers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompareFunction {
    Never,
    Less,
    Equal,
    LessEqual,
    Greater,
    NotEqual,
    GreaterEqual,
    Always,
}

/// Winding order of front-facing triangles.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FrontFace {
    #[default]
    #[serde(alias = "counter_clockwise")]
    Ccw,
    #[serde(alias = "clockwise")]
    Cw,
}

/// On-disk encoding for terrain heightmap texels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HeightmapFormat {
    /// 16-bit unsigned normalised texels.
    #[serde(alias = "r16unorm", alias = "r16_unorm")]
    R16Unorm,
    /// 32-bit IEEE float texels.
    #[serde(alias = "r32_float")]
    R32Float,
}

impl HeightmapFormat {
    /// Bytes per heightmap texel.
    #[must_use]
    pub const fn bytes_per_texel(self) -> usize {
        match self {
            Self::R16Unorm => 2,
            Self::R32Float => 4,
        }
    }
}

/// Built-in GPU pipeline family targeted by a material.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaterialPipelineKind {
    Unlit,
    Lit,
    Pbr,
    Stylized,
}

/// Controls how a 3D mesh or tilemap participates in shadow-map and scene passes.
#[repr(u8)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum ShadowCastingMode {
    /// Draws in scene passes and casts shadows with front-face culling on
    /// single-sided materials, so back faces write shadow depth. A
    /// single-sided surface with a single-sided material whose front faces
    /// the light casts nothing in this mode; use
    /// [`ShadowCastingMode::TwoSided`] for open or single-sided casters. A
    /// double-sided material disables shadow culling and casts from both
    /// sides, as [`ShadowCastingMode::TwoSided`] does.
    #[default]
    On = 0,
    /// Draws in scene passes only and casts no shadows.
    Off = 1,
    /// Draws in scene passes and casts shadows with face culling disabled so
    /// both front and back faces write shadow depth. Single-sided geometry
    /// casts shadows regardless of which side faces the light.
    TwoSided = 2,
    /// Draws in shadow passes only (with front-face culling on single-sided
    /// materials and both sides on double-sided materials, matching
    /// [`ShadowCastingMode::On`]) and is omitted from scene passes, culling,
    /// depth, motion vectors, picking, and draw statistics.
    ShadowsOnly = 3,
}

impl ShadowCastingMode {
    /// All modes in wire-discriminant order.
    pub const ALL: &'static [Self] = &[Self::On, Self::Off, Self::TwoSided, Self::ShadowsOnly];

    /// Authored string name matching the descriptor enum variant.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::On => "On",
            Self::TwoSided => "TwoSided",
            Self::ShadowsOnly => "ShadowsOnly",
        }
    }

    /// Parse a mode from its authored string name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "Off" => Some(Self::Off),
            "On" => Some(Self::On),
            "TwoSided" => Some(Self::TwoSided),
            "ShadowsOnly" => Some(Self::ShadowsOnly),
            _ => None,
        }
    }

    pub(crate) const fn from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::On),
            1 => Some(Self::Off),
            2 => Some(Self::TwoSided),
            3 => Some(Self::ShadowsOnly),
            _ => None,
        }
    }

    pub(crate) const fn casts_shadows(self) -> bool {
        !matches!(self, Self::Off)
    }

    pub(crate) const fn draws_in_scene(self) -> bool {
        !matches!(self, Self::ShadowsOnly)
    }

    pub(crate) const fn is_two_sided(self) -> bool {
        matches!(self, Self::TwoSided)
    }
}

/// Alpha blending/cutoff mode.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum AlphaMode {
    Opaque,
    Cutoff(f32),
    Blend,
}

#[cfg(test)]
#[path = "tests/graphics.rs"]
mod tests;
