use std::path::Path;

#[cfg(feature = "editor-package-acacia-rendering")]
use acacia_app::App;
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
use super::{app_stack, render_preview, ui_bridge, viewport, world_node, OwnedApp, SCRIPTS_DIR};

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
        return Err(PlayError::backend(
            "headless rendering is not available in this editor build profile",
        ));
    }

    #[cfg(feature = "editor-package-acacia-rendering")]
    {
        let width = width.max(1);
        let height = height.max(1);

        with_offscreen_app(app_stack::build_render_app(), |app| {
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
            viewport::apply_to_world(&mut app.world, width, height, true);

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
            let pixels = read_texture_rgba8(&gpu, texture, width, height);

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
mod tests {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    use super::*;

    fn app_with_shutdown_counter(counter: Arc<AtomicUsize>) -> App {
        let mut app = App::new();
        app.add_shutdown_hook("offscreen-test-counter", move |_| {
            counter.fetch_add(1, Ordering::SeqCst);
            Ok(())
        });
        app
    }

    fn app_with_shutdown_failure(counter: Arc<AtomicUsize>) -> App {
        let mut app = App::new();
        app.add_shutdown_hook("offscreen-test-failure", move |_| {
            counter.fetch_add(1, Ordering::SeqCst);
            Err("injected offscreen shutdown failure".to_string())
        });
        app
    }

    #[test]
    fn offscreen_app_success_and_error_shutdown_exactly_once() {
        let success_shutdowns = Arc::new(AtomicUsize::new(0));
        let result =
            with_offscreen_app(app_with_shutdown_counter(success_shutdowns.clone()), |_| {
                Ok(42_u32)
            });
        assert_eq!(result.unwrap(), 42);
        assert_eq!(success_shutdowns.load(Ordering::SeqCst), 1);

        let error_shutdowns = Arc::new(AtomicUsize::new(0));
        let result =
            with_offscreen_app::<()>(app_with_shutdown_counter(error_shutdowns.clone()), |_| {
                Err(PlayError::backend("injected render failure"))
            });
        assert!(matches!(result, Err(PlayError::Backend(_))));
        assert_eq!(error_shutdowns.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn offscreen_app_reports_and_combines_shutdown_failures() {
        let shutdowns = Arc::new(AtomicUsize::new(0));
        let error =
            with_offscreen_app(app_with_shutdown_failure(shutdowns.clone()), |_| Ok(42_u32))
                .expect_err("shutdown failure must fail the operation");
        assert!(
            error
                .to_string()
                .contains("injected offscreen shutdown failure"),
            "got: {error}"
        );
        assert_eq!(shutdowns.load(Ordering::SeqCst), 1);

        let shutdowns = Arc::new(AtomicUsize::new(0));
        let error = with_offscreen_app::<()>(app_with_shutdown_failure(shutdowns.clone()), |_| {
            Err(PlayError::backend("injected render failure"))
        })
        .expect_err("operation and shutdown failures must be combined");
        let message = error.to_string();
        assert!(
            message.contains("injected render failure"),
            "got: {message}"
        );
        assert!(
            message.contains("injected offscreen shutdown failure"),
            "got: {message}"
        );
        assert_eq!(shutdowns.load(Ordering::SeqCst), 1);
    }
}
