//! Loader that bridges the importer-emitted particle-effect cache and the
//! runtime [`ParticleEffect`] asset.
//!
//! The pattern mirrors `acacia-material`: decode the stored binary form and
//! resolve every referenced [`AssetId`](acacia_core::AssetId) through
//! [`LoadContext::add_dependency`]. A particle effect is authored as a
//! `.acaciadata` document whose catalog `type_name` is
//! `"acacia.vfx.particleeffect"`.
//!
//! Decoding goes through [`decode_effect`], so a document with a missing or
//! unsupported schema is refused. An effect the validator reports errors for fails
//! to load, naming every error.
//!
//! The effect's asset dependencies, all registered here so the asset system
//! drives them to `Loaded` alongside the effect:
//!
//! - the optional render `texture`;
//! - the optional render `mesh` (`RenderMode::Mesh`) and a `MeshSurface`
//!   shape's mesh (3D builds only);
//! - each `sub_emitters` child effect — a `ParticleEffect` depending on other
//!   `ParticleEffect`s.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};

use crate::effect::{ParticleEffect, decode_effect};

/// Per-world switch shared with [`VfxPlugin`](crate::VfxPlugin)'s registered
/// particle-effect loader so a dimension that installs
/// [`VfxMeshSource`](crate::mesh_source::VfxMeshSource) enables render and
/// shape mesh dependency registration regardless of plugin registration order.
pub(crate) struct VfxMeshDependencies(Arc<AtomicBool>);

impl acacia_core::Resource for VfxMeshDependencies {}

impl VfxMeshDependencies {
    pub(crate) fn new() -> Self {
        Self(Arc::new(AtomicBool::new(false)))
    }

    pub(crate) fn enable(&self) {
        self.0.store(true, Ordering::Release);
    }

    pub(crate) fn loader(&self) -> WorldParticleEffectLoader {
        WorldParticleEffectLoader {
            mesh_dependencies: Arc::clone(&self.0),
        }
    }
}

pub(crate) struct WorldParticleEffectLoader {
    mesh_dependencies: Arc<AtomicBool>,
}

impl AssetLoader for WorldParticleEffectLoader {
    type Asset = ParticleEffect;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<ParticleEffect, AssetError> {
        let effect = ParticleEffectLoader.load(bytes, ctx)?;
        if self.mesh_dependencies.load(Ordering::Acquire) {
            for mesh in [Some(effect.render.mesh), effect.shape.mesh()].into_iter().flatten() {
                if !mesh.is_nil() {
                    ctx.add_dependency(mesh.id());
                }
            }
        }
        Ok(effect)
    }

    fn extensions(&self) -> &[&str] {
        ParticleEffectLoader.extensions()
    }
}

/// Loads `.acaciadata` files with header `type = "acacia.vfx.particleeffect"`
/// into [`ParticleEffect`].
pub struct ParticleEffectLoader;

impl AssetLoader for ParticleEffectLoader {
    type Asset = ParticleEffect;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<ParticleEffect, AssetError> {
        let value =
            acacia_binary::binary_value::decode(bytes).map_err(|error| AssetError::Deserialize(error.to_string()))?;
        let effect = decode_effect(value).map_err(|error| AssetError::Deserialize(error.to_string()))?;
        let report = effect.validate();
        if report.has_errors() {
            let errors: Vec<String> = report.errors().map(ToString::to_string).collect();
            return Err(AssetError::Deserialize(format!(
                "invalid particle effect: {}",
                errors.join("; ")
            )));
        }
        for warning in report.warnings() {
            tracing::warn!("particle effect: {warning}");
        }

        // Register every referenced asset so the system resolves them alongside
        // the effect. A nil reference is an authoring hole, not a dependency.
        if !effect.render.texture.is_nil() {
            ctx.add_dependency(effect.render.texture.id());
        }
        for sub in &effect.sub_emitters {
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
