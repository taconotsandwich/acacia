//! Shared authored material assets, schemas, and asset loaders.

mod instance;
mod layout;
mod loader;
mod pass_tag;
mod sampler;
mod shader;

pub use instance::{MATERIAL_INSTANCE_SCHEMA, MaterialInstance, MaterialInstanceDescriptor, MaterialInstanceTexture};
pub use layout::{MaterialBindingLayout, MaterialLayoutError, PROJECT_MATERIAL_BINDING_DOMAIN};
pub use loader::{MaterialInstanceLoader, MaterialShaderLoader};
pub use pass_tag::MaterialPassTag;
#[cfg(any(feature = "authoring", test))]
pub use pass_tag::{MaterialPassTagDiagnostic, material_pass_tag_diagnostics};
pub use sampler::TextureSampler;
pub use shader::{
    MATERIAL_ALPHA_CUTOFF_FIELD, MATERIAL_DOUBLE_SIDED_FIELD, MATERIAL_SHADER_SCHEMA, MaterialBlendMode,
    MaterialCullMode, MaterialPass, MaterialPassDescriptor, MaterialPbrLobes, MaterialProperty,
    MaterialPropertyDescriptor, MaterialPropertyKind, MaterialPropertyValueError, MaterialSampler,
    MaterialSamplerDescriptor, MaterialShader, MaterialShaderDescriptor, MaterialShaderRender,
    MaterialShaderRenderDescriptor, MaterialSurfaceError, MaterialSurfaceState, MaterialSystemUniforms,
    MaterialTextureBinding, material_binding_signature, material_property_key,
};

#[cfg(test)]
#[path = "tests/material/mod.rs"]
mod tests;
