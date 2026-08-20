//! Loader that bridges the importer-emitted particle-effect cache and the
//! runtime [`ParticleEffect`] asset.
//!
//! The pattern mirrors `acacia-material`: deserialize the stored binary form and
//! resolve every referenced [`AssetId`] through
//! [`LoadContext::add_dependency`]. A particle effect is authored as a
//! `.acaciadata` document whose catalog `type_name` is
//! `"acacia.vfx.particleeffect"`; the document carries a top-level
//! `type = "acacia.vfx.particleeffect"` envelope field that serde ignores
//! ([`ParticleEffect`] has no `deny_unknown_fields`).
//!
//! The effect has three kinds of asset dependency, all registered here so the
//! asset system drives them to `Loaded` alongside the effect:
//!
//! - the optional `texture`, stored as a bare [`AssetId`] (the concrete
//!   `Texture` lives in `acacia-gpu`, which this crate deliberately does not
//!   depend on);
//! - the optional `mesh` instanced by `RenderMode::Mesh`, stored as a typed
//!   [`AssetRef<Mesh>`](acacia_core::AssetRef);
//! - each `sub_emitters` child effect, stored as a typed
//!   [`AssetRef<ParticleEffect>`](acacia_core::AssetRef) — a `ParticleEffect`
//!   depending on other `ParticleEffect`s.

use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};

use crate::effect::ParticleEffect;

/// Loads `.acaciadata` files with header `type = "acacia.vfx.particleeffect"`
/// into [`ParticleEffect`].
pub struct ParticleEffectLoader;

impl AssetLoader for ParticleEffectLoader {
    type Asset = ParticleEffect;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<ParticleEffect, AssetError> {
        let value = acacia_binary::binary_value::decode(bytes)
            .map_err(|error| AssetError::Deserialize(error.to_string()))?;
        // The `type = "..."` envelope key is ignored via serde's
        // implicit-ignore behavior (`ParticleEffect` has no
        // `deny_unknown_fields`), exactly like the material loaders.
        let effect: ParticleEffect = acacia_binary::from_value(value)
            .map_err(|error| AssetError::Deserialize(error.to_string()))?;

        // Register every referenced asset so the system resolves them alongside
        // the effect.
        if let Some(texture) = effect.texture {
            ctx.add_dependency(texture);
        }
        // A nil mesh reference is an authoring hole, not a dependency; the
        // render side warns once and keeps the emitter visible.
        #[cfg(feature = "particles3d")]
        if !effect.mesh.is_nil() {
            ctx.add_dependency(effect.mesh.id());
        }
        for sub in &effect.sub_emitters {
            // A nil child reference is an authoring hole, not a dependency.
            if !sub.effect.is_nil() {
                ctx.add_dependency(sub.effect.id());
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
