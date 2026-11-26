use std::{cell::RefCell, path::Path, rc::Rc};

use acacia_console::LogCollectorReceiver;
use acacia_editor_host::{
    editor_services::{EditorServiceInputs, EditorServices},
    model_thumbnails::THUMBNAIL_RENDER_SIZE,
    render_coordinator::VisibleRenderers,
    startup::{create_dock, prepare_editor, renderers::initialize_renderers},
    viewport_contract::ViewportRenderer,
};
use acacia_gpu::GpuDevice;

pub fn create(
    project: &Path,
    logs: LogCollectorReceiver,
    startup: &crate::startup::EditorStartup,
    gpu: GpuDevice,
) -> Result<EditorServices, String> {
    // The dock resolves the user's folders once; the session keeps its recent
    // projects there too.
    let dock = create_dock();
    let prepared =
        prepare_editor(project, false, dock.user_paths()).map_err(|error| error.to_string())?;
    if let Some(failure) = &prepared.failure {
        startup.failed(failure.clone());
        tracing::error!(project = %project.display(), %failure, "startup project failed to load");
    }
    let mut session = prepared.session;
    #[cfg(feature = "editor-package-acacia-rendering3d")]
    let renderer = |width, height| ViewportRenderer::new_with_gpu(width, height, gpu.clone());
    // Without 3D rendering the viewports are stand-ins that draw nothing.
    #[cfg(not(feature = "editor-package-acacia-rendering3d"))]
    let renderer = {
        drop(gpu);
        ViewportRenderer::new
    };
    let mut renderers = VisibleRenderers {
        viewport: renderer(1, 1),
        asset_preview: renderer(1, 1),
        game_view: renderer(1, 1),
    };
    let mut thumbnail_renderer = renderer(THUMBNAIL_RENDER_SIZE, THUMBNAIL_RENDER_SIZE);
    initialize_renderers(
        &mut session,
        &mut renderers,
        &mut thumbnail_renderer,
        dock.user_paths(),
    );
    let services = EditorServices::new(EditorServiceInputs {
        session: Rc::new(RefCell::new(session)),
        managed_editor: Rc::default(),
        dock,
        renderers,
        thumbnail_renderer,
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
