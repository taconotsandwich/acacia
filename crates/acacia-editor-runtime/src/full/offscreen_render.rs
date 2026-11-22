//! A frame of a world drawn outside Play, for an agent or a script that asks
//! for a screenshot of the world document at a size of its choosing. No play
//! session exists to draw it, so it draws in an app of its own, built on the
//! player's plugin assembly for the project, and runs frames until the
//! world's assets are in.

use std::path::Path;

#[cfg(feature = "editor-package-acacia-rendering")]
use std::time::{Duration, Instant};

#[cfg(feature = "editor-package-acacia-rendering")]
use acacia_app::App;
#[cfg(feature = "editor-package-acacia-rendering")]
use acacia_ecs::World;
use acacia_editor_play::{PlayError, RenderedFrame};
use acacia_node::NodeFile;
#[cfg(feature = "editor-package-acacia-rendering")]
use acacia_runtime::PlayerComposition;
#[cfg(feature = "editor-package-acacia-rendering")]
use acacia_scripting_core::field_map::load_named_field_map;

#[cfg(feature = "editor-package-acacia-rendering")]
use acacia_gpu::{GpuDevice, TextureStore, read_texture_rgba8};
#[cfg(feature = "editor-package-acacia-rendering")]
use acacia_node::{NodeComponentRegistry, load_node_file_into_world};
#[cfg(feature = "editor-package-acacia-rendering")]
use acacia_render::frame_target::{FrameTarget, FrameTargetDescriptor};

#[cfg(feature = "editor-package-acacia-rendering")]
use super::{
    OwnedApp, SCRIPTS_DIR, imported_assets, present, project_config, render_preview, ui_bridge,
    world_node,
};

/// How long a frame may wait on the assets its world names.
#[cfg(feature = "editor-package-acacia-rendering")]
const SETTLE_TIMEOUT: Duration = Duration::from_secs(30);

#[cfg(feature = "editor-package-acacia-rendering")]
fn with_offscreen_app<T>(
    app: App,
    operation: impl FnOnce(&mut App) -> Result<T, PlayError>,
) -> Result<T, PlayError> {
    let mut app = OwnedApp::new(app);
    let operation = operation(&mut app);
    let finish = app.finish();
    match (operation, finish) {
        (Ok(value), Ok(())) => Ok(value),
        (Err(error), Ok(())) => Err(error),
        (Ok(_), Err(finish_error)) => Err(PlayError::backend(format!(
            "offscreen application finalization failed: {finish_error}"
        ))),
        (Err(error), Err(finish_error)) => Err(PlayError::backend(format!(
            "{error}; offscreen application finalization also failed: {finish_error}"
        ))),
    }
}

pub(super) fn render_frame(
    node_file: &NodeFile,
    project_root: &Path,
    width: u32,
    height: u32,
    output: &Path,
) -> Result<RenderedFrame, PlayError> {
    #[cfg(not(feature = "editor-package-acacia-rendering"))]
    {
        let _ = (node_file, project_root, width, height, output);
        Err(PlayError::backend(
            "headless rendering is not available in this editor build profile",
        ))
    }

    #[cfg(feature = "editor-package-acacia-rendering")]
    {
        let (width, height) = (width.max(1), height.max(1));
        let screen = acacia_runtime::OffscreenScreen {
            width,
            height,
            scale_factor: 1.0,
            focused: true,
        };
        let graphics = present::graphics_config(project_root)?;
        let (app, composition) = present::build_player_app(project_root, false, screen, &graphics)?;
        with_offscreen_app(app, |app| {
            load_world(app, &composition, node_file, project_root)?;
            let gpu = app
                .world
                .get_resource::<GpuDevice>()
                .ok_or_else(|| {
                    PlayError::backend("no GPU adapter is available for offscreen rendering")
                })?
                .clone();
            let textures = app
                .world
                .get_resource_mut::<TextureStore>()
                .ok_or_else(|| PlayError::backend("texture store is missing"))?;
            let target = FrameTargetDescriptor::game_view(width, height)
                .with_debug_readback()
                .create(&gpu, textures);
            app.world.insert_resource(target);
            settle(app)?;
            save_frame_target(&app.world, output)
        })
    }
}

/// Load `node_file` into `app` the way Play loads it, with the project's
/// settings, renderers and imports in. Scripts are dropped: a screenshot
/// shows the world as authored, not its behaviour.
#[cfg(feature = "editor-package-acacia-rendering")]
fn load_world(
    app: &mut App,
    composition: &PlayerComposition,
    node_file: &NodeFile,
    project_root: &Path,
) -> Result<(), PlayError> {
    if app
        .world
        .get_resource::<acacia_loader::AssetServer>()
        .is_none()
    {
        app.add_plugin(acacia_loader::AssetLoaderPlugin);
    }
    project_config::mount_project_imports(app, project_root)?;
    acacia_app::load_all_authored_settings(&mut app.world, project_root);
    composition.apply_renderers(app).map_err(|error| {
        PlayError::backend(format!(
            "failed to merge the project's camera renderers: {error}"
        ))
    })?;

    let scripts_dir = project_root.join(SCRIPTS_DIR);
    let field_map = if scripts_dir.join("field_map.bin").exists()
        || scripts_dir.join("behavior_manifest.json").exists()
    {
        Some(load_named_field_map(&scripts_dir).map_err(|err| {
            PlayError::backend(format!(
                "compiled script metadata in {} is invalid: {err}",
                scripts_dir.display()
            ))
        })?)
    } else {
        None
    };
    let (canonical, _logs) = {
        let registry = app
            .world
            .get_resource::<NodeComponentRegistry>()
            .ok_or_else(|| PlayError::backend("node component registry is not registered"))?;
        // Scripts are dropped here, so no script registers former keys.
        world_node::canonicalize_file(
            node_file,
            &registry,
            field_map.as_ref(),
            &acacia_scripting_core::ScriptReferenceFieldRegistry::default(),
            false,
            project_root,
        )?
    };
    load_node_file_into_world(&mut app.world, &canonical)
        .map_err(|err| PlayError::backend(format!("world load failed: {err}")))?;
    ui_bridge::hydrate_documents_from_project(&mut app.world, project_root).map_err(|error| {
        PlayError::backend(format!(
            "failed to hydrate UI documents from the import manifest: {error}"
        ))
    })?;
    // Fill the world's imported mesh, material, and animation handles from
    // the import store before the placeholders go in, so a placeholder only
    // stands in for geometry the store cannot serve.
    imported_assets::hydrate_render_assets_from_project(&mut app.world, project_root).map_err(
        |error| {
            PlayError::backend(format!(
                "failed to hydrate imported render assets from the import manifest: {error}"
            ))
        },
    )?;
    #[cfg(feature = "editor-package-acacia-rendering3d")]
    render_preview::inject_placeholder_geometry(&mut app.world);
    Ok(())
}

/// Run frames until one starts and ends with no load in flight, so the
/// frame it draws shows every asset the world names.
#[cfg(feature = "editor-package-acacia-rendering")]
fn settle(app: &mut App) -> Result<(), PlayError> {
    let deadline = Instant::now() + SETTLE_TIMEOUT;
    loop {
        let settled = !loading(&app.world);
        let pending = acacia_gpu::PipelineCache::pending_lookups_on_thread();
        app.update();
        let pipelines_ready = acacia_gpu::PipelineCache::pending_lookups_on_thread() == pending;
        if settled && !loading(&app.world) && pipelines_ready {
            app.world
                .get_resource::<FrameTarget>()
                .ok_or_else(|| PlayError::backend("the world has no frame target to read"))?
                .render_result()
                .map_err(PlayError::backend)?;
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(PlayError::backend(format!(
                "the world's assets or render pipelines were still loading after {}s",
                SETTLE_TIMEOUT.as_secs()
            )));
        }
        std::thread::yield_now();
    }
}

#[cfg(feature = "editor-package-acacia-rendering")]
fn loading(world: &World) -> bool {
    world
        .get_resource::<acacia_loader::AssetServer>()
        .is_some_and(|server| server.has_loads_in_flight() || server.has_pending_import_refreshes())
}

/// Write the frame `world`'s frame target holds to `output`.
#[cfg(feature = "editor-package-acacia-rendering")]
pub(super) fn save_frame_target(world: &World, output: &Path) -> Result<RenderedFrame, PlayError> {
    let (Some(gpu), Some(target), Some(textures)) = (
        world.get_resource::<GpuDevice>(),
        world.get_resource::<FrameTarget>(),
        world.get_resource::<TextureStore>(),
    ) else {
        return Err(PlayError::backend("the world has no frame target to read"));
    };
    target.render_result().map_err(PlayError::backend)?;
    let texture = textures
        .texture(target.texture)
        .map_err(|err| PlayError::backend(format!("render target texture missing: {err}")))?;
    let (width, height) = (target.width, target.height);
    let pixels = pollster::block_on(read_texture_rgba8(&gpu, texture, width, height));
    let (non_blank, mean_luma) = render_preview::summarize_pixels(&pixels);
    let image = image::RgbaImage::from_raw(width, height, pixels)
        .ok_or_else(|| PlayError::backend("rendered pixel buffer size mismatch"))?;
    image
        .save(output)
        .map_err(|err| PlayError::backend(format!("failed to write image: {err}")))?;
    Ok(RenderedFrame {
        path: output.to_path_buf(),
        width,
        height,
        non_blank,
        mean_luma,
    })
}

#[cfg(all(test, feature = "editor-package-acacia-rendering"))]
#[path = "../tests/full/offscreen_render/mod.rs"]
mod tests;
