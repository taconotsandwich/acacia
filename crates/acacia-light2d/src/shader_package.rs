use std::collections::BTreeSet;

use acacia_ecs::World;
use acacia_gpu::ShaderArtifactPackage;
use acacia_shader::{ShaderVariantCache, VariantKey};

pub(crate) fn fixed(world: &World, name: &str) -> Option<ShaderArtifactPackage> {
    variant(world, name, BTreeSet::new())
}

/// The baked package of `name` compiled with `defines`.
pub(crate) fn variant(
    world: &World,
    name: &str,
    defines: BTreeSet<String>,
) -> Option<ShaderArtifactPackage> {
    world
        .get_resource::<ShaderVariantCache>()?
        .library()
        .package(&VariantKey::new(name, defines))
        .ok()
        .cloned()
}
