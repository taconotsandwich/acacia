use std::{cell::RefCell, path::Path, rc::Rc};

use acacia_console::LogCollectorReceiver;
use acacia_editor::project::ProjectLock;
use acacia_editor_host::{
    editor_services::{EditorServiceInputs, EditorServices, EditorServicesInitError},
    launcher::CliLauncher,
    startup::{EditorStartupError, create_dock, prepare_editor},
};
use acacia_editor_protocol::{editor_lock::EditorPresence, startup::StartupStep};
use acacia_gpu::GpuDevice;

#[derive(Debug)]
pub enum EditorServicesCreateError {
    Prepare(Box<EditorStartupError>),
    Init(EditorServicesInitError),
}

impl std::fmt::Display for EditorServicesCreateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Prepare(source) => write!(f, "{source}"),
            Self::Init(source) => write!(f, "{source}"),
        }
    }
}

impl std::error::Error for EditorServicesCreateError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Prepare(source) => Some(source.as_ref()),
            Self::Init(source) => Some(source),
        }
    }
}

/// Open `project` in a session that takes over `presence`, the editor lock of
/// that project. An editor that recovers without its project releases it.
pub fn create(
    project: &Path,
    presence: EditorPresence,
    logs: LogCollectorReceiver,
    startup: &crate::startup::EditorStartup,
    gpu: GpuDevice,
    sources: crate::surfaces::SurfaceSources,
) -> Result<EditorServices, EditorServicesCreateError> {
    crate::initialize_editor_registry();
    // The dock resolves the user's folders once; the session keeps its recent
    // projects there too.
    let dock = create_dock();
    let mut prepared = prepare_editor(
        project,
        false,
        dock.user_paths().and_then(CliLauncher::of_user),
        &|event| startup.report(event),
    )
    .map_err(|error| EditorServicesCreateError::Prepare(Box::new(error)))?;
    if let Some(failure) = &prepared.failure {
        startup.failed(failure.to_string());
        presence.release();
    }
    prepared.session.set_project_lock(ProjectLock::of(presence));
    startup.step(StartupStep::Renderers);
    #[cfg(feature = "editor-package-acacia-rendering3d")]
    let (session, world_views) = {
        use acacia_editor_host::{
            model_thumbnails::THUMBNAIL_RENDER_SIZE, startup::renderers::initialize_renderers,
            viewport_startup::project_supports_render,
        };
        use acacia_rendering_editor::{startup::Renderers, viewport::ViewportRenderer};
        let mut session = prepared.session;
        let project_path = session.project_path();
        if !project_path.is_empty() && !project_supports_render(Path::new(project_path)) {
            drop((gpu, sources));
            (session, None)
        } else {
            let renderer = |width, height| ViewportRenderer::new_with_gpu(width, height, gpu.clone());
            let mut renderers = Renderers {
                viewport: renderer(1, 1),
                asset_preview: renderer(1, 1),
                game_view: renderer(1, 1),
                thumbnails: renderer(THUMBNAIL_RENDER_SIZE, THUMBNAIL_RENDER_SIZE),
            };
            renderers.viewport.publish_frames_to(sources.world);
            renderers.asset_preview.publish_frames_to(sources.asset_preview);
            renderers.game_view.publish_frames_to(sources.game_view);
            let mut world_views = renderers.into_world_views();
            initialize_renderers(&mut session, &mut world_views, dock.user_paths());
            (session, Some(world_views))
        }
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
    })
    .map_err(EditorServicesCreateError::Init)?
    // The editor crates of the packages this editor links run in its process.
    .with_linked_editors(Rc::new(acacia_editor_rs::LinkedEditorSession::default()));
    // The play child opens no devices, so the editor reads the pads for it.
    #[cfg(feature = "editor-package-acacia-input")]
    if let Some(gamepads) = acacia_input_editor::play_gamepads::PlayGamepads::system() {
        services.read_play_input(Box::new(gamepads));
    }
    Ok(services)
}
