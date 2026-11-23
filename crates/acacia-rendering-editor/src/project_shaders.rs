//! Syncs compiled project shader libraries from [`ProjectImportStore`] into a
//! world's [`ShaderVariantCache`] and prepares scene pipelines before the next
//! frame.

use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use acacia_asset::{AssetRegistryError, ImportTarget, ProjectImportStore};
use acacia_core::{Asset, AssetState};
use acacia_ecs::World;
use acacia_gpu::{PipelineCache, ShaderModuleStore};
use acacia_loader::AssetServer;
use acacia_node::ScenePreparers;
use acacia_render::material::{MaterialInstance, MaterialShader};
use acacia_shader::{Shader, ShaderLibrary, ShaderVariantCache};

const MATERIAL_SETTLE_TIMEOUT: Duration = Duration::from_secs(30);

pub(crate) fn base_editor_shader_library() -> Arc<ShaderLibrary> {
    static BASE: OnceLock<Arc<ShaderLibrary>> = OnceLock::new();
    Arc::clone(BASE.get_or_init(acacia_editor_shaders::editor_shader_library))
}

fn shader_libraries_equal(left: &Arc<ShaderLibrary>, right: &Arc<ShaderLibrary>) -> bool {
    Arc::ptr_eq(left, right) || (left.len() == right.len() && left.iter().zip(right.iter()).all(|(a, b)| a == b))
}

fn resolve_world_shader_library(
    store: &ProjectImportStore,
    target: &ImportTarget,
) -> Result<(Arc<ShaderLibrary>, Arc<ShaderLibrary>), AssetRegistryError> {
    let base = base_editor_shader_library();
    let library = match store.read_shader_library(target)? {
        Some(bytes) => {
            let project = ShaderLibrary::decode(&bytes).map_err(|error| {
                AssetRegistryError::Import(format!("failed to decode compiled project shader library: {error}"))
            })?;
            if project.is_empty() {
                Arc::clone(&base)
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
        None => Arc::clone(&base),
    };
    Ok((base, library))
}

fn run_scene_preparers(world: &mut World) -> Result<(), AssetRegistryError> {
    ScenePreparers::prepare(world)
        .map_err(|error| AssetRegistryError::Import(format!("failed to prepare world after shader swap: {error}")))
}

fn settle_pending_import_refreshes(world: &World) -> Result<(), AssetRegistryError> {
    let Some(server) = world.get_resource::<AssetServer>() else {
        return Ok(());
    };
    let deadline = Instant::now() + MATERIAL_SETTLE_TIMEOUT;
    while server.has_pending_import_refreshes() {
        server.process_dependencies();
        if !server.has_pending_import_refreshes() {
            break;
        }
        if Instant::now() >= deadline {
            return Err(AssetRegistryError::Import(
                "timed out waiting for pending project import refreshes before shader warm-up".into(),
            ));
        }
        std::thread::yield_now();
    }
    Ok(())
}

fn has_loading_authored_materials(server: &AssetServer) -> bool {
    const AUTHORED_MATERIAL_TYPES: [&str; 3] = [
        <MaterialInstance as Asset>::TYPE_NAME,
        <MaterialShader as Asset>::TYPE_NAME,
        <Shader as Asset>::TYPE_NAME,
    ];
    server
        .entry_ids_matching(|entry| AUTHORED_MATERIAL_TYPES.contains(&entry.type_name.as_str()))
        .into_iter()
        .any(|id| {
            server
                .get_untyped_handle(id)
                .is_some_and(|handle| handle.state() == AssetState::Loading)
        })
}

fn settle_authored_material_assets(world: &World) -> Result<bool, AssetRegistryError> {
    let Some(server) = world.get_resource::<AssetServer>() else {
        return Ok(false);
    };
    if !has_loading_authored_materials(&server) {
        return Ok(false);
    }
    let deadline = Instant::now() + MATERIAL_SETTLE_TIMEOUT;
    loop {
        server.process_dependencies();
        if !has_loading_authored_materials(&server) && !server.has_pending_import_refreshes() {
            return Ok(true);
        }
        if Instant::now() >= deadline {
            return Err(AssetRegistryError::Import(
                "timed out waiting for authored material assets before shader warm-up".into(),
            ));
        }
        std::thread::yield_now();
    }
}

fn prepare_world_after_shader_swap(world: &mut World) -> Result<(), AssetRegistryError> {
    // Refresh already-loaded assets from the mounted import store before scene
    // preparation runs so material shaders and shader assets match the new
    // shader library.
    settle_pending_import_refreshes(world)?;
    run_scene_preparers(world)?;
    // A first swap onto a populated world can start initial async loads for
    // authored materials during preparation; finish them and warm once more so
    // their pipelines exist before the next frame.
    if settle_authored_material_assets(world)? {
        run_scene_preparers(world)?;
    }
    Ok(())
}

fn install_world_shader_library(
    world: &mut World,
    base: Arc<ShaderLibrary>,
    library: Arc<ShaderLibrary>,
) -> Result<(), AssetRegistryError> {
    let (changed, deduplicate_base) = {
        let cache = world.resource::<ShaderVariantCache>();
        let current = cache.library();
        let equal = shader_libraries_equal(current, &library);
        let deduplicate_base = equal && Arc::ptr_eq(&library, &base) && !Arc::ptr_eq(current, &library);
        (!equal, deduplicate_base)
    };
    if !changed && !deduplicate_base {
        return Ok(());
    }
    let mut shader_modules = world.remove_resource::<ShaderModuleStore>();
    let mut pipelines = world.remove_resource::<PipelineCache>();
    world
        .resource_mut::<ShaderVariantCache>()
        .replace_library(library, shader_modules.as_mut(), pipelines.as_mut());
    if let Some(shader_modules) = shader_modules {
        world.insert_resource(shader_modules);
    }
    if let Some(pipelines) = pipelines {
        world.insert_resource(pipelines);
    }
    if changed {
        prepare_world_after_shader_swap(world)?;
    }
    Ok(())
}

/// Read the compiled project shader library from `store` for `target`, merge
/// it onto the editor's baked shader library, install the result into
/// `world`'s [`ShaderVariantCache`], and run registered scene preparers when
/// the library changed so replacement pipelines exist before the next frame.
#[cfg(any(feature = "runtime", test))]
pub(crate) fn sync_world_shaders(
    world: &mut World,
    store: &ProjectImportStore,
    target: &ImportTarget,
) -> Result<(), AssetRegistryError> {
    if world.get_resource::<ShaderVariantCache>().is_none() {
        return Ok(());
    }
    let (base, library) = resolve_world_shader_library(store, target)?;
    install_world_shader_library(world, base, library)
}

/// Validate the project's compiled shader library, mount `store` into `world`'s
/// [`AssetServer`], and sync the merged shader library so scene preparation
/// reads the new catalog and shader outputs together.
#[cfg(feature = "host")]
pub(crate) fn mount_world_project_imports(
    world: &mut World,
    store: &Arc<ProjectImportStore>,
    target: &ImportTarget,
) -> Result<(), AssetRegistryError> {
    let resolved = world
        .get_resource::<ShaderVariantCache>()
        .is_some()
        .then(|| resolve_world_shader_library(store, target))
        .transpose()?;
    let mut server = world
        .get_resource_mut::<AssetServer>()
        .ok_or_else(|| AssetRegistryError::Import("viewport asset server is not registered".into()))?;
    acacia_loader::development::mount_project_imports(&mut server, Arc::clone(store), target.clone())?;
    if let Some((base, library)) = resolved {
        install_world_shader_library(world, base, library)?;
    }
    Ok(())
}

/// Finish initial authored-material loads started during progressive authoring
/// world load and warm pipelines for those and any newly hydrated materials.
#[cfg(feature = "host")]
pub(crate) fn prepare_world_after_hydration(
    world: &mut World,
    hydrated_materials: usize,
) -> Result<(), AssetRegistryError> {
    let settled_authored = settle_authored_material_assets(world)?;
    if settled_authored || hydrated_materials > 0 {
        run_scene_preparers(world)?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/project_shaders.rs"]
mod tests;
