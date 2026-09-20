use std::{cell::RefCell, path::Path, rc::Rc};

use acacia_console::{ConsoleTracingLayer, LogCollectorReceiver};
use acacia_editor_host::{
    editor_services::{EditorServiceInputs, EditorServices},
    model_thumbnails::THUMBNAIL_RENDER_SIZE,
    render_coordinator::VisibleRenderers,
    startup::{create_dock, initialize_dock, prepare_editor, renderers::initialize_renderers},
    viewport_contract::ViewportRenderer,
};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt, EnvFilter};

pub fn install_logging(sender: acacia_console::LogCollectorSender) {
    let _ = tracing_subscriber::registry()
        .with(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn")))
        .with(ConsoleTracingLayer::new(sender))
        .with(
            tracing_subscriber::fmt::layer()
                .with_writer(std::io::stderr)
                .with_ansi(false),
        )
        .try_init();
}

pub fn create(project: &Path, logs: LogCollectorReceiver) -> Result<EditorServices, String> {
    let prepared = prepare_editor(project, false).map_err(|error| error.to_string())?;
    let mut session = prepared.session;
    // The viewport's baked shaders target wgpu. Its offscreen device stays
    // separate from the application's native presentation device.
    #[cfg(feature = "editor-package-acacia-rendering3d")]
    let gpu = acacia_editor_host::viewport_world::app::create_editor_gpu()
        .map_err(|error| error.to_string())?;
    let renderer = |width, height| {
        #[cfg(feature = "editor-package-acacia-rendering3d")]
        return ViewportRenderer::new_with_gpu(width, height, gpu.clone());
        #[cfg(not(feature = "editor-package-acacia-rendering3d"))]
        ViewportRenderer::new(width, height)
    };
    let mut renderers = VisibleRenderers {
        viewport: renderer(1, 1),
        asset_preview: renderer(1, 1),
        game_view: renderer(1, 1),
    };
    let mut thumbnail_renderer = renderer(THUMBNAIL_RENDER_SIZE, THUMBNAIL_RENDER_SIZE);
    initialize_renderers(&mut session, &mut renderers, &mut thumbnail_renderer);
    let mut dock = create_dock();
    dock.set_managed_panels(
        acacia_editor_host::managed_editor::presentation::managed_window_panels(
            &prepared.declarations,
        ),
    );
    initialize_dock(&mut session, &mut dock);
    EditorServices::new(EditorServiceInputs {
        session: Rc::new(RefCell::new(session)),
        managed_editor: Rc::new(RefCell::new(prepared.declarations)),
        dock,
        renderers,
        thumbnail_renderer,
        logs,
    })
}
