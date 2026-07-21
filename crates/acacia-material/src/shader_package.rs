use std::collections::BTreeSet;

use acacia_gpu::api::ShaderArtifactPackage;
use acacia_shader::{ShaderError, ShaderLibrary, VariantKey};

pub(crate) fn fixed(
    library: &ShaderLibrary,
    name: &str,
) -> Result<ShaderArtifactPackage, ShaderError> {
    variant(library, name, BTreeSet::new())
}

pub(crate) fn variant(
    library: &ShaderLibrary,
    name: &str,
    defines: BTreeSet<String>,
) -> Result<ShaderArtifactPackage, ShaderError> {
    library.package(&VariantKey::new(name, defines)).cloned()
}
