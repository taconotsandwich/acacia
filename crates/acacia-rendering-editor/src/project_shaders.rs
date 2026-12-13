//! Syncs compiled project shader libraries from [`ProjectImportStore`] into a
//! world's [`ShaderVariantCache`].

use std::sync::{Arc, OnceLock};

use acacia_asset::{AssetRegistryError, ImportTarget, ProjectImportStore};
use acacia_ecs::World;
use acacia_gpu::ShaderModuleStore;
use acacia_shader::{ShaderLibrary, ShaderVariantCache};

fn base_editor_shader_library() -> Arc<ShaderLibrary> {
    static BASE: OnceLock<Arc<ShaderLibrary>> = OnceLock::new();
    Arc::clone(BASE.get_or_init(acacia_editor_shaders::editor_shader_library))
}

/// Read the compiled project shader library from `store` for `target`, merge
/// it onto the editor's baked shader library, and install the result into
/// `world`'s [`ShaderVariantCache`], destroying only changed or removed GPU
/// shader modules.
pub(crate) fn sync_world_shaders(
    world: &mut World,
    store: &ProjectImportStore,
    target: &ImportTarget,
) -> Result<(), AssetRegistryError> {
    if world.get_resource::<ShaderVariantCache>().is_none() {
        return Ok(());
    }
    let base = base_editor_shader_library();
    let library = match store.read_shader_library(target)? {
        Some(bytes) => {
            let project = ShaderLibrary::decode(&bytes).map_err(|error| {
                AssetRegistryError::Import(format!("failed to decode compiled project shader library: {error}"))
            })?;
            if project.is_empty() {
                base
            } else {
                let mut merged = ShaderLibrary::new();
                merged.merge_from(&base).map_err(|error| {
                    AssetRegistryError::Import(format!("failed to copy editor shader library: {error}"))
                })?;
                merged.merge_from(&project).map_err(|error| {
                    AssetRegistryError::Import(format!("failed to merge compiled project shader library: {error}"))
                })?;
                Arc::new(merged)
            }
        }
        None => base,
    };
    let mut shader_modules = world.remove_resource::<ShaderModuleStore>();
    world
        .resource_mut::<ShaderVariantCache>()
        .replace_library(library, shader_modules.as_mut());
    if let Some(shader_modules) = shader_modules {
        world.insert_resource(shader_modules);
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/project_shaders.rs"]
mod tests;
