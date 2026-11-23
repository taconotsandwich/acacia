use std::collections::BTreeSet;

use acacia_gpu::api::ShaderArtifactPackage;
use acacia_shader::{ShaderError, ShaderLibrary, VariantKey};

pub(crate) fn fixed(library: &ShaderLibrary, name: &str) -> Result<ShaderArtifactPackage, ShaderError> {
    variant(library, name, BTreeSet::new())
}

pub(crate) fn variant(
    library: &ShaderLibrary,
    name: &str,
    defines: BTreeSet<String>,
) -> Result<ShaderArtifactPackage, ShaderError> {
    library.package(&VariantKey::new(name, defines)).cloned()
}

pub(crate) fn surface_variant(
    library: &ShaderLibrary,
    kind: crate::surface_variants::SurfaceShaderKind,
    name: &str,
    defines: BTreeSet<String>,
) -> Result<ShaderArtifactPackage, ShaderError> {
    if !kind.supports(&defines, name == "unlit_forward") {
        return Err(ShaderError::PackageNotFound {
            shader: name.into(),
            defines: defines.iter().cloned().collect::<Vec<_>>().join(","),
        });
    }
    variant(library, name, defines)
}
