use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_vfx::ParticleEffect;
use acacia_vfx::engine::component_kit::ParticleEffectLoader;

pub(crate) struct ParticleEffectLoader3D;

impl AssetLoader for ParticleEffectLoader3D {
    type Asset = ParticleEffect;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<ParticleEffect, AssetError> {
        let effect = ParticleEffectLoader.load(bytes, ctx)?;
        for mesh in [
            Some(acacia_vfx::engine::effect::render(&effect).mesh),
            acacia_vfx::engine::effect::shape(&effect).mesh(),
        ]
        .into_iter()
        .flatten()
        {
            if !mesh.is_nil() {
                ctx.add_dependency(mesh.id());
            }
        }
        Ok(effect)
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

#[cfg(test)]
#[path = "tests/loader/mod.rs"]
mod tests;
