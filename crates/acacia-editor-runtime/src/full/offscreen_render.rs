use std::path::Path;

#[cfg(feature = "editor-package-acacia-rendering")]
use acacia_app::App;
#[cfg(feature = "editor-package-acacia-rendering")]
use acacia_editor_play::PlayViewport;
use acacia_editor_play::{PlayError, RenderedFrame};
use acacia_node::NodeFile;
#[cfg(feature = "editor-package-acacia-rendering")]
use acacia_scripting_core::field_map::load_named_field_map;

#[cfg(feature = "editor-package-acacia-rendering")]
use acacia_gpu::{read_texture_rgba8, GpuDevice, TextureStore};
#[cfg(feature = "editor-package-acacia-rendering")]
use acacia_node::{load_node_file_into_world, NodeComponentRegistry};
#[cfg(feature = "editor-package-acacia-rendering")]
use acacia_render::frame_target::FrameTargetDescriptor;

#[cfg(feature = "editor-package-acacia-rendering")]
use super::{
    app_stack, imported_assets, project_config, render_preview, ui_bridge, viewport, world_node,
    OwnedApp, SCRIPTS_DIR,
};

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
        let width = width.max(1);
        let height = height.max(1);

        let config = acacia_gpu::adapter::graphics_config_from_adapter_env()
            .map_err(|error| PlayError::backend(error.to_string()))?;
        let gpu = app_stack::create_offscreen_gpu(&config)
            .map_err(|error| PlayError::backend(format!("no GPU adapter: {error}")))?;
        with_offscreen_app(app_stack::build_render_app(Some(gpu)), |app| {
            // Install the project's engine packages before anything reads the
            // component registry: canonicalization rejects any component whose
            // plugin is absent, so an unanimated stack fails every scene that
            // uses one (`unknown component: <uuid>`).
            project_config::apply_engine_packages(app, project_root)?;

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

            // Translate authoring components into canonical descriptor form, then
            // load into the live world. Scripts are dropped: a screenshot renders
            // geometry as authored, not behavior.
            let (canonical, _logs) = {
                let registry = app
                    .world
                    .get_resource::<NodeComponentRegistry>()
                    .ok_or_else(|| {
                        PlayError::backend("node component registry is not registered")
                    })?;
                world_node::canonicalize_file(
                    node_file,
                    &registry,
                    field_map.as_ref(),
                    false,
                    project_root,
                )?
            };
            load_node_file_into_world(&mut app.world, &canonical)
                .map_err(|err| PlayError::backend(format!("world load failed: {err}")))?;
            ui_bridge::hydrate_documents_from_project(&mut app.world, project_root).map_err(
                |error| {
                    PlayError::backend(format!(
                        "failed to hydrate UI documents from the import manifest: {error}"
                    ))
                },
            )?;
            // Fill the world's imported mesh, material, and animation handles from
            // the project's import store. An editor-time project has no built
            // runtime catalog, so the asset server resolves none of them and no
            // number of extra frames would: nothing ever issues the load. This
            // is the same hydration the interactive viewport performs, so a
            // screenshot shows what Game View shows.
            imported_assets::hydrate_render_assets_from_project(&mut app.world, project_root)
                .map_err(|error| {
                    PlayError::backend(format!(
                        "failed to hydrate imported render assets from the import manifest: {error}"
                    ))
                })?;
            let screen = PlayViewport {
                width,
                height,
                ..PlayViewport::default()
            };
            viewport::apply_to_world(&mut app.world, screen, true);

            // After hydration, so placeholders stand in only for geometry the
            // import store could not serve.
            #[cfg(feature = "editor-package-acacia-rendering3d")]
            render_preview::inject_placeholder_geometry(&mut app.world);

            if app.world.get_resource::<GpuDevice>().is_none() {
                return Err(PlayError::backend(
                    "no GPU adapter is available for offscreen rendering",
                ));
            }

            let target = {
                let gpu = app
                    .world
                    .remove_resource::<GpuDevice>()
                    .expect("GpuDevice present");
                let mut textures = app
                    .world
                    .remove_resource::<TextureStore>()
                    .ok_or_else(|| PlayError::backend("texture store is missing"))?;
                let target = FrameTargetDescriptor::editor_viewport(width, height)
                    .with_debug_readback()
                    .create(&gpu, &mut textures);
                app.world.insert_resource(gpu);
                app.world.insert_resource(textures);
                target
            };

            app.world.insert_resource(target.clone());
            app.update();

            let gpu = app
                .world
                .get_resource::<GpuDevice>()
                .expect("GpuDevice present after render");
            let textures = app
                .world
                .get_resource::<TextureStore>()
                .expect("TextureStore present after render");
            let texture = textures.texture(target.texture).map_err(|err| {
                PlayError::backend(format!("render target texture missing: {err}"))
            })?;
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
        })
    }
}

#[cfg(all(test, feature = "editor-package-acacia-rendering"))]
#[path = "../tests/full/offscreen_render/mod.rs"]
mod tests;
