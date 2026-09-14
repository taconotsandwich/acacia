use acacia_editor_host::managed_editor::load_project_editor_declarations;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use acacia_console::{ConsoleTracingLayer, LogCollector};
use acacia_editor::play::PlayChild;
use acacia_editor::session::EditorSession;
use acacia_editor::state::EditorPanelSnapshot;
use acacia_editor_host::project_window::ProjectWindowCoordinator;
use acacia_editor_manifest::build_builtin_manifest;
use slint::ComponentHandle;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::EnvFilter;

use crate::dock::sinks::verify_panel_sink_bindings;
use crate::managed_editor::ManagedEditorDeclarations;
use crate::{BuildContract, EditorBridge, GameViewContract, MainWindow, ViewportContract};
use acacia_editor::dock::controller::DockState;

use super::action_context::{ActionContext, ActionState};
use super::action_registry::wire_actions;
use super::action_surface::ActionSurface;
use super::app_state::{INITIAL_DOCK_H, INITIAL_DOCK_W};
use super::game_view::seed_game_view_profiles;
use super::gpu_context::EditorGpuContext;
use super::live_control::LiveDispatcher;
use super::live_endpoint::LiveEndpoint;
use super::managed_declarations::{
    managed_menu_entries, managed_window_panels, node_create_menu_entries,
};
use super::play_session::sync_play_session_state;
use super::project_capabilities::{
    initial_panel_availability, sync_package_capabilities_for_project,
};
use super::project_paths::loaded_project_root;
use super::recent_projects::refresh_recent_project_rows;
use super::render_timer::start_viewport_timer;
use super::shell_actions::wire_main_window_close_guard;
use super::smoke_mode::run_smoke_mode;
use super::startup_host::{build_startup_editor, startup_project_path};
use super::surface_sync::sync_all_surfaces;
use super::template_presets::seed_new_project_template_presets;
use super::ui_resources::UiResources;
use super::viewport_context::sync_viewport_context_from_dock;
use super::viewport_startup::create_startup_renderers;
use super::wheel_scroll::install_wheel_scroll_hook;
use super::window_lifecycle::request_startup_maximize;
use acacia_editor_host::background_work::BackgroundWorkCoordinator;
use acacia_editor_host::play_presentation::PlayPresentation;
use acacia_editor_host::render_coordinator::{RenderCoordinator, VIEWPORT_SETTLE_FRAME_REQUESTS};
use acacia_editor_host::viewport_input::ViewportInput;

use acacia_editor_host::project_packages::validate_startup_editor_package_support;

enum ApplicationState {
    Smoke {
        session: Rc<RefCell<EditorSession>>,
        managed_editor: Rc<RefCell<ManagedEditorDeclarations>>,
        snapshot: Box<EditorPanelSnapshot>,
        project_root: Rc<PathBuf>,
        ui: Box<UiResources>,
    },
    Interactive {
        actions: ActionContext,
        viewport_input: Rc<RefCell<ViewportInput>>,
        live_dispatcher: Option<LiveDispatcher>,
    },
}

pub(super) struct EditorApplication {
    window: Option<MainWindow>,
    gpu_context: Option<EditorGpuContext>,
    state: Option<ApplicationState>,
    viewport_timer: Option<slint::Timer>,
    live_endpoint: Option<LiveEndpoint>,
}

impl EditorApplication {
    pub(super) fn new() -> Result<Self, Box<dyn std::error::Error>> {
        // Panel refreshes are dispatched from the editor's panel registry, so a
        // registry panel with no sink binding (or a binding for a panel that no
        // longer exists) would silently stop refreshing. Fail here instead.
        verify_panel_sink_bindings()
            .map_err(|err| std::io::Error::other(format!("panel sink check failed: {err}")))?;

        // Route engine events into both the editor console and the launcher's
        // per-project stderr log. `try_init` keeps repeated test setup harmless.
        let (log_tx, log_rx) = LogCollector::channel();
        let env_filter =
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn"));
        let _ = tracing_subscriber::registry()
            .with(env_filter)
            .with(ConsoleTracingLayer::new(log_tx))
            .with(
                tracing_subscriber::fmt::layer()
                    .with_writer(std::io::stderr)
                    .with_ansi(false),
            )
            .try_init();

        // The shared GPU must be initialized and queue-primed before Slint
        // installs its platform TLS. The root then drops the window before it.
        let gpu_context = EditorGpuContext::initialize()?;

        let startup_project_root = startup_project_path();
        validate_startup_editor_package_support(&startup_project_root)
            .map_err(|err| std::io::Error::other(format!("editor package check failed: {err}")))?;
        let smoke_mode =
            std::env::var_os("ACACIA_EDITOR_SHELL_SMOKE").is_some_and(|value| value == "1");
        let (host, session) = build_startup_editor(&startup_project_root, smoke_mode)?;
        if let Err(err) = session.register_existing_project(&startup_project_root) {
            eprintln!("acacia-editor-shell: could not register startup project in recents: {err}");
        }
        let session = Rc::new(RefCell::new(session));
        let managed_editor = Rc::new(RefCell::new(
            load_project_editor_declarations(&startup_project_root, None).map_err(|err| {
                std::io::Error::other(format!("managed editor startup failed: {err}"))
            })?,
        ));
        crate::managed_editor::apply_startup_inspector_editors(
            &mut session.borrow_mut(),
            &managed_editor.borrow(),
        );
        let snapshot = session.borrow().snapshot();
        let project_root = Rc::new(startup_project_root);

        let window = MainWindow::new()?;
        window.window().set_maximized(true);
        install_wheel_scroll_hook(window.window());
        {
            let bridge = window.global::<EditorBridge>();
            let viewport = window.global::<ViewportContract>();
            let build = window.global::<BuildContract>();
            let manifest = session.borrow().component_manifest().cloned();
            let manifest = match manifest {
                Some(manifest) => manifest,
                None => build_builtin_manifest()?,
            };
            let declarations = managed_editor.borrow();
            bridge.set_node_create_menu_entries(node_create_menu_entries(&declarations, &manifest));
            bridge.set_managed_menu_items(managed_menu_entries(&declarations));
            drop(declarations);
            sync_package_capabilities_for_project(
                &bridge,
                &viewport,
                &build,
                project_root.as_path(),
            );
        }
        let ui = UiResources::new();
        sync_all_surfaces(&window, &snapshot, ui.floating_windows(), ui.thumbnails());
        #[cfg(feature = "editor-package-acacia-graph")]
        super::graph_surface::sync_graph_surface(
            &window,
            &session,
            ui.floating_windows(),
            ui.graph_surface(),
        );

        if smoke_mode {
            let _ = host;
            return Ok(Self {
                window: Some(window),
                gpu_context,
                state: Some(ApplicationState::Smoke {
                    session,
                    managed_editor,
                    snapshot: Box::new(snapshot),
                    project_root,
                    ui: Box::new(ui),
                }),
                viewport_timer: None,
                live_endpoint: None,
            });
        }

        let project_windows = Rc::new(ProjectWindowCoordinator::from_current_process()?);
        let renderers = create_startup_renderers(
            &window,
            &session,
            ui.floating_windows(),
            gpu_context.as_ref(),
        );
        let (visible_renderers, thumbnail_renderer) = renderers.into_domains();
        let render = RenderCoordinator::new(visible_renderers, VIEWPORT_SETTLE_FRAME_REQUESTS);
        session
            .borrow_mut()
            .install_play_backend(PlayChild::new())
            .map_err(std::io::Error::other)?;
        sync_play_session_state(
            &window,
            ui.floating_windows(),
            session.borrow().play_session_state(),
        );
        let background = BackgroundWorkCoordinator::new(
            log_rx,
            thumbnail_renderer,
            &session.borrow(),
            project_root.as_path(),
            Rc::clone(&project_windows),
        );

        let dock_state = acacia_paths::AcaciaPaths::discover()
            .map(DockState::with_paths)
            .unwrap_or_else(|err| {
                tracing::error!("failed to resolve global editor state paths: {err}");
                DockState::new()
            });
        let dock = Rc::new(RefCell::new(dock_state));
        {
            let mut dock_state = dock.borrow_mut();
            dock_state.set_panel_availability(initial_panel_availability(project_root.as_ref()));
            dock_state.set_managed_panels(managed_window_panels(&managed_editor.borrow()));
        }

        let play_presentation = PlayPresentation::new(&session, &render, &dock);
        let viewport_input = Rc::new(RefCell::new(ViewportInput::default()));
        let actions = ActionContext::compose(ActionState {
            session,
            project_root,
            project_windows,
            play_presentation,
            render,
            background,
            dock,
            managed_editor,
            ui,
            viewport_input: Rc::clone(&viewport_input),
        });

        {
            let bridge = window.global::<EditorBridge>();
            let viewport = window.global::<ViewportContract>();
            let game_view = window.global::<GameViewContract>();
            let build = window.global::<BuildContract>();
            sync_package_capabilities_for_project(
                &bridge,
                &viewport,
                &build,
                actions.project_root().as_ref(),
            );
            game_view.set_game_view_profile_index(1);
            seed_game_view_profiles(&game_view);
            seed_new_project_template_presets(&bridge);
        }
        wire_actions(ActionSurface::main(&window), &actions);
        wire_main_window_close_guard(&window, &actions);
        refresh_recent_project_rows(
            &window,
            actions.ui().floating_windows(),
            &actions.session().borrow(),
        );
        {
            let mut dock_state = actions.dock().borrow_mut();
            if let Some(open_project_root) = loaded_project_root(actions.session()) {
                dock_state.set_panel_availability(initial_panel_availability(&open_project_root));
                if let Err(error) = dock_state.bind_project(open_project_root) {
                    eprintln!("acacia-editor-shell: rejected dock layout: {error}");
                    tracing::error!("rejected dock layout: {error}");
                }
            }
            dock_state.set_area(INITIAL_DOCK_W, INITIAL_DOCK_H);
            crate::dock::bind::push_models(&mut dock_state, &window);
        }
        sync_viewport_context_from_dock(
            &window,
            actions.dock(),
            actions.session(),
            actions.render(),
            actions.ui().floating_windows(),
        );

        let viewport_timer = start_viewport_timer(&window, &actions, &viewport_input);
        let live_dispatcher = LiveDispatcher::new(host, actions.clone());

        Ok(Self {
            window: Some(window),
            gpu_context,
            state: Some(ApplicationState::Interactive {
                actions,
                viewport_input,
                live_dispatcher: Some(live_dispatcher),
            }),
            viewport_timer: Some(viewport_timer),
            live_endpoint: None,
        })
    }

    pub(super) fn run(mut self) -> Result<(), Box<dyn std::error::Error>> {
        let result = match self.state.as_ref() {
            Some(ApplicationState::Smoke { .. }) => self.run_smoke(),
            Some(ApplicationState::Interactive { .. }) => self.run_interactive(),
            None => unreachable!("application must own a lifecycle state before run"),
        };
        self.shutdown();
        result
    }

    fn run_smoke(&self) -> Result<(), Box<dyn std::error::Error>> {
        let window = self.window.as_ref().expect("application window");
        let Some(ApplicationState::Smoke {
            session,
            managed_editor,
            snapshot,
            project_root,
            ui,
        }) = self.state.as_ref()
        else {
            unreachable!("smoke runner requires smoke state");
        };
        run_smoke_mode(
            window,
            session,
            project_root,
            managed_editor,
            snapshot,
            ui.floating_windows(),
            ui.thumbnails(),
        )
    }

    fn run_interactive(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        self.window.as_ref().expect("application window").show()?;
        let dispatcher = match self.state.as_mut() {
            Some(ApplicationState::Interactive {
                live_dispatcher, ..
            }) => live_dispatcher
                .take()
                .expect("interactive dispatcher starts exactly once"),
            _ => unreachable!("interactive runner requires interactive state"),
        };
        self.live_endpoint = Some(LiveEndpoint::start(
            self.window.as_ref().expect("application window"),
            dispatcher,
        ));

        let window = self.window.as_ref().expect("application window");
        let Some(ApplicationState::Interactive { actions, .. }) = self.state.as_ref() else {
            unreachable!("interactive runner requires interactive state");
        };
        request_startup_maximize(window);
        let floating_restore_errors = actions
            .ui()
            .floating_windows()
            .restore_panels(window, actions);
        for (panel, error) in floating_restore_errors {
            super::dock_actions::rollback_failed_float(window, actions, panel.as_str(), error);
        }
        if std::env::var_os("ACACIA_EDITOR_SHELL_CLOSE_PROBE").is_some() {
            #[cfg(feature = "editor-package-acacia-rendering3d")]
            if let Some(gpu_context) = self.gpu_context.as_ref() {
                gpu_context.exercise_close_probe();
            }
            let weak = window.as_weak();
            slint::Timer::single_shot(std::time::Duration::from_millis(1_000), move || {
                if let Some(window) = weak.upgrade() {
                    window.global::<crate::EditorActions>().invoke_file_exit();
                }
            });
        }
        window
            .run()
            .map_err(|error| Box::new(error) as Box<dyn std::error::Error>)
    }

    fn shutdown(&mut self) {
        drop(self.live_endpoint.take());
        drop(self.viewport_timer.take());
        if let Some(state) = self.state.take() {
            match state {
                ApplicationState::Interactive {
                    actions,
                    viewport_input,
                    live_dispatcher,
                } => {
                    drop(live_dispatcher);
                    actions.background().shutdown();
                    actions.ui().floating_windows().release_all_windows();
                    actions.render().shutdown();
                    actions.ui().thumbnails().clear_all();
                    actions.ui().toasts().clear();
                    drop(viewport_input);
                    drop(actions);
                }
                ApplicationState::Smoke {
                    session,
                    managed_editor,
                    snapshot,
                    project_root,
                    ui,
                } => {
                    ui.floating_windows().release_all_windows();
                    ui.thumbnails().clear_all();
                    ui.toasts().clear();
                    drop((session, managed_editor, snapshot, project_root, ui));
                }
            }
        }
        drop(self.window.take());
        drop(self.gpu_context.take());
    }
}

impl Drop for EditorApplication {
    fn drop(&mut self) {
        self.shutdown();
    }
}
