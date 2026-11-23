use acacia_core::AlphaMode;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de, ser::SerializeMap};

use super::{MaterialPass, MaterialPassDescriptor, MaterialShader};

pub const MATERIAL_ALPHA_CUTOFF_FIELD: &str = "_acacia_alpha_cutoff";
pub const MATERIAL_DOUBLE_SIDED_FIELD: &str = "_acacia_double_sided";

#[derive(Debug, Clone, PartialEq)]
pub enum MaterialShaderRenderDescriptor {
    Passes { passes: Vec<MaterialPassDescriptor> },
    Pbr { lobes: MaterialPbrLobes },
    Unlit,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialPbrLobes {
    #[serde(default)]
    pub clearcoat: bool,
    #[serde(default)]
    pub sheen: bool,
    #[serde(default)]
    pub specular: bool,
    #[serde(default)]
    pub anisotropy: bool,
    #[serde(default)]
    pub transmission: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum MaterialShaderRender {
    Passes {
        passes: Vec<MaterialPass>,
    },
    Pbr {
        lobes: MaterialPbrLobes,
        system_uniforms: MaterialSystemUniforms,
    },
    Unlit {
        system_uniforms: MaterialSystemUniforms,
    },
}

impl MaterialShaderRender {
    pub fn explicit_passes(&self) -> Option<&[MaterialPass]> {
        match self {
            Self::Passes { passes } => Some(passes),
            Self::Pbr { .. } | Self::Unlit { .. } => None,
        }
    }

    pub fn system_uniforms(&self) -> Option<MaterialSystemUniforms> {
        match self {
            Self::Passes { .. } => None,
            Self::Pbr { system_uniforms, .. } | Self::Unlit { system_uniforms } => Some(*system_uniforms),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialSurfaceState {
    #[serde(default = "opaque")]
    pub alpha_mode: AlphaMode,
    #[serde(default)]
    pub double_sided: bool,
}

fn opaque() -> AlphaMode {
    AlphaMode::Opaque
}

impl Default for MaterialSurfaceState {
    fn default() -> Self {
        Self {
            alpha_mode: AlphaMode::Opaque,
            double_sided: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MaterialSurfaceError {
    #[error("material surface alpha cutoff must be finite")]
    NonFiniteAlphaCutoff,
    #[error("material system uniform fields overlap")]
    SystemFieldsOverlap,
    #[error("invalid material system uniform offset {offset}")]
    SystemFieldOutOfBounds { offset: u32 },
    #[error("material property '{property}' claims an engine-owned system field")]
    PropertyClaimsSystemField { property: String },
    #[error("material property '{property}' exceeds its uniform buffer")]
    PropertyOutsideUniform { property: String },
    #[error("material property '{property}' overlaps an engine-owned system field")]
    PropertyOverlapsSystemField { property: String },
    #[error("explicit-pass material has no surface state")]
    MissingSurfaceState,
    #[error("material uniform payload does not match its shader layout: expected {expected} words, got {actual}")]
    UniformPayloadSize { expected: usize, actual: usize },
}

impl MaterialSurfaceState {
    pub fn validate(self) -> Result<(), MaterialSurfaceError> {
        if matches!(self.alpha_mode, AlphaMode::Cutoff(value) if !value.is_finite()) {
            return Err(MaterialSurfaceError::NonFiniteAlphaCutoff);
        }
        Ok(())
    }

    pub fn write_uniforms(self, shader: &MaterialShader, words: &mut [u32]) -> Result<(), MaterialSurfaceError> {
        self.validate()?;
        shader.validate_uniform_layout()?;
        let fields = shader
            .render
            .system_uniforms()
            .ok_or(MaterialSurfaceError::MissingSurfaceState)?;
        if words.len() != shader.uniform_size as usize / 4 {
            return Err(MaterialSurfaceError::UniformPayloadSize {
                expected: shader.uniform_size as usize / 4,
                actual: words.len(),
            });
        }
        words[fields.alpha_cutoff_offset as usize / 4] = match self.alpha_mode {
            AlphaMode::Cutoff(value) => value.to_bits(),
            _ => 0,
        };
        words[fields.double_sided_offset as usize / 4] = u32::from(self.double_sided);
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MaterialSystemUniforms {
    pub alpha_cutoff_offset: u32,
    pub double_sided_offset: u32,
}

impl MaterialShader {
    pub fn validate_uniform_layout(&self) -> Result<(), MaterialSurfaceError> {
        let system = self.render.system_uniforms();
        if let Some(fields) = system {
            if fields.alpha_cutoff_offset == fields.double_sided_offset {
                return Err(MaterialSurfaceError::SystemFieldsOverlap);
            }
            for offset in [fields.alpha_cutoff_offset, fields.double_sided_offset] {
                if !offset.is_multiple_of(4) || offset.checked_add(4).is_none_or(|end| end > self.uniform_size) {
                    return Err(MaterialSurfaceError::SystemFieldOutOfBounds { offset });
                }
            }
        }
        for property in &self.properties {
            if system.is_some() && property.shader_name().starts_with("_acacia_") {
                return Err(MaterialSurfaceError::PropertyClaimsSystemField {
                    property: property.name().to_owned(),
                });
            }
            let Some(range) = property.uniform_range() else {
                continue;
            };
            if !range.start.is_multiple_of(4) || range.end > self.uniform_size || range.end <= range.start {
                return Err(MaterialSurfaceError::PropertyOutsideUniform {
                    property: property.name().to_owned(),
                });
            }
            if let Some(fields) = system {
                for offset in [fields.alpha_cutoff_offset, fields.double_sided_offset] {
                    if range.start < offset + 4 && offset < range.end {
                        return Err(MaterialSurfaceError::PropertyOverlapsSystemField {
                            property: property.name().to_owned(),
                        });
                    }
                }
            }
        }
        Ok(())
    }
}

impl MaterialShaderRenderDescriptor {
    pub fn explicit_passes(&self) -> Option<&[MaterialPassDescriptor]> {
        match self {
            Self::Passes { passes } => Some(passes),
            Self::Pbr { .. } | Self::Unlit => None,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PbrDeclaration {
    #[serde(default)]
    lobes: MaterialPbrLobes,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct UnlitDeclaration {}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PbrSurface {
    lobes: MaterialPbrLobes,
    system_uniforms: MaterialSystemUniforms,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct UnlitSurface {
    system_uniforms: MaterialSystemUniforms,
}

#[derive(Deserialize)]
#[serde(bound(deserialize = "Pass: Deserialize<'de>, Pbr: Deserialize<'de>, Unlit: Deserialize<'de>"))]
struct RenderFields<Pass, Pbr, Unlit> {
    #[serde(default, deserialize_with = "present")]
    passes: Option<Vec<Pass>>,
    #[serde(default, deserialize_with = "present")]
    pbr: Option<Pbr>,
    #[serde(default, deserialize_with = "present")]
    unlit: Option<Unlit>,
}

fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(deserializer: D) -> Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
}

const EXCLUSIVE_RENDER: &str = "material shader requires exactly one of passes, pbr, or unlit";

impl Serialize for MaterialShaderRenderDescriptor {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(1))?;
        match self {
            Self::Passes { passes } => map.serialize_entry("passes", passes)?,
            Self::Pbr { lobes } => map.serialize_entry("pbr", &PbrDeclaration { lobes: *lobes })?,
            Self::Unlit => map.serialize_entry("unlit", &UnlitDeclaration {})?,
        }
        map.end()
    }
}

impl<'de> Deserialize<'de> for MaterialShaderRenderDescriptor {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let fields =
            RenderFields::<MaterialPassDescriptor, PbrDeclaration, UnlitDeclaration>::deserialize(deserializer)?;
        match (fields.passes, fields.pbr, fields.unlit) {
            (Some(passes), None, None) => Ok(Self::Passes { passes }),
            (None, Some(PbrDeclaration { lobes }), None) => Ok(Self::Pbr { lobes }),
            (None, None, Some(UnlitDeclaration {})) => Ok(Self::Unlit),
            _ => Err(de::Error::custom(EXCLUSIVE_RENDER)),
        }
    }
}

impl Serialize for MaterialShaderRender {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(1))?;
        match self {
            Self::Passes { passes } => map.serialize_entry("passes", passes)?,
            Self::Pbr { lobes, system_uniforms } => map.serialize_entry(
                "pbr",
                &PbrSurface {
                    lobes: *lobes,
                    system_uniforms: *system_uniforms,
                },
            )?,
            Self::Unlit { system_uniforms } => map.serialize_entry(
                "unlit",
                &UnlitSurface {
                    system_uniforms: *system_uniforms,
                },
            )?,
        }
        map.end()
    }
}

impl<'de> Deserialize<'de> for MaterialShaderRender {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let fields = RenderFields::<MaterialPass, PbrSurface, UnlitSurface>::deserialize(deserializer)?;
        match (fields.passes, fields.pbr, fields.unlit) {
            (Some(passes), None, None) => Ok(Self::Passes { passes }),
            (None, Some(PbrSurface { lobes, system_uniforms }), None) => Ok(Self::Pbr { lobes, system_uniforms }),
            (None, None, Some(UnlitSurface { system_uniforms })) => Ok(Self::Unlit { system_uniforms }),
            _ => Err(de::Error::custom(EXCLUSIVE_RENDER)),
        }
    }
}
