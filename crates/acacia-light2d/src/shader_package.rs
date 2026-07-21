use std::collections::BTreeSet;

use acacia_ecs::World;
use acacia_gpu::ShaderArtifactPackage;
use acacia_shader::{ShaderVariantCache, VariantKey};

pub(crate) fn fixed(world: &World, name: &str) -> Option<ShaderArtifactPackage> {
    world
        .get_resource::<ShaderVariantCache>()?
        .library()
        .package(&VariantKey::new(name, BTreeSet::new()))
        .ok()
        .cloned()
}
