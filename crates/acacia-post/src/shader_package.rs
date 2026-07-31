use std::collections::BTreeSet;

use acacia_ecs::World;
use acacia_gpu::ShaderArtifactPackage;
use acacia_shader::{ShaderError, ShaderLibrary, ShaderVariantCache, VariantKey};

pub(crate) fn fixed(world: &World, name: &str) -> Option<ShaderArtifactPackage> {
    variant(world, name, BTreeSet::new())
}

pub(crate) fn library_fixed(
    library: &ShaderLibrary,
    name: &str,
) -> Result<ShaderArtifactPackage, ShaderError> {
    library
        .package(&VariantKey::new(name, BTreeSet::new()))
        .cloned()
}

pub(crate) fn variant(
    world: &World,
    name: &str,
    defines: BTreeSet<String>,
) -> Option<ShaderArtifactPackage> {
    let cache = world.get_resource::<ShaderVariantCache>()?;
    cache
        .library()
        .package(&VariantKey::new(name, defines))
        .ok()
        .cloned()
}
