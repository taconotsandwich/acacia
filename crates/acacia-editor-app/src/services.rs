use std::{cell::RefCell, path::Path, rc::Rc};

use acacia_console::LogCollectorReceiver;
use acacia_editor_host::{
    editor_services::{EditorServiceInputs, EditorServices},
    startup::{create_dock, prepare_editor},
};
use acacia_gpu::GpuDevice;

pub fn create(
    project: &Path,
    logs: LogCollectorReceiver,
    startup: &crate::startup::EditorStartup,
    gpu: GpuDevice,
    sources: crate::surfaces::SurfaceSources,
) -> Result<EditorServices, String> {
    crate::initialize_editor_registry();
    // The dock resolves the user's folders once; the session keeps its recent
    // projects there too.
    let dock = create_dock();
    let prepared =
        prepare_editor(project, false, dock.user_paths()).map_err(|error| error.to_string())?;
    if let Some(failure) = &prepared.failure {
        startup.failed(failure.clone());
        tracing::error!(project = %project.display(), %failure, "startup project failed to load");
    }
    #[cfg(feature = "editor-package-acacia-rendering3d")]
    let (session, world_views) = {
        use acacia_editor_host::{
            model_thumbnails::THUMBNAIL_RENDER_SIZE, startup::renderers::initialize_renderers,
        };
        use acacia_rendering_editor::{startup::Renderers, viewport::ViewportRenderer};
        let renderer = |width, height| ViewportRenderer::new_with_gpu(width, height, gpu.clone());
        let mut renderers = Renderers {
            viewport: renderer(1, 1),
            asset_preview: renderer(1, 1),
            game_view: renderer(1, 1),
            thumbnails: renderer(THUMBNAIL_RENDER_SIZE, THUMBNAIL_RENDER_SIZE),
        };
        renderers.viewport.publish_frames_to(sources.world);
        renderers
            .asset_preview
            .publish_frames_to(sources.asset_preview);
        renderers.game_view.publish_frames_to(sources.game_view);
        let mut world_views = renderers.into_world_views();
        let mut session = prepared.session;
        initialize_renderers(&mut session, &mut world_views, dock.user_paths());
        (session, Some(world_views))
    };
    // An editor without 3D rendering links no World View.
    #[cfg(not(feature = "editor-package-acacia-rendering3d"))]
    let (session, world_views) = {
        drop((gpu, sources));
        (prepared.session, None)
    };
    let services = EditorServices::new(EditorServiceInputs {
        session: Rc::new(RefCell::new(session)),
        managed_editor: Rc::default(),
        dock,
        world_views,
        logs,
    })?
    // The editor crates of the packages this editor links run in its process.
    .with_linked_editors(Rc::new(acacia_editor_rs::LinkedEditorSession::default()));
    // The play child opens no devices, so the editor reads the pads for it.
    #[cfg(feature = "editor-package-acacia-input")]
    if let Some(gamepads) = acacia_input_editor::play_gamepads::PlayGamepads::system() {
        services.read_play_input(Box::new(gamepads));
    }
    Ok(services)
}
