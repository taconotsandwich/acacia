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
pub enum FilterMode {
    #[default]
    Nearest = 0,
    Linear = 1,
}

impl FilterMode {
    /// Decode a FFI/binary `u8` tag (`0` = `Nearest`, `1` = `Linear`).
    #[must_use]
    #[doc(hidden)]
    pub const fn from_u8(value: u8) -> Option<Self> {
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
pub enum TextureWrapMode {
    #[default]
    Repeat = 0,
    Clamp = 1,
    Mirror = 2,
}

impl TextureWrapMode {
    /// Decode a FFI/binary `u8` tag (`0` = `Repeat`, `1` = `Clamp`, `2` = `Mirror`).
    #[must_use]
    #[doc(hidden)]
    pub const fn from_u8(value: u8) -> Option<Self> {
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
    #[serde(alias = "r16unorm")]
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

#[cfg(test)]
#[path = "tests/graphics.rs"]
mod tests;
