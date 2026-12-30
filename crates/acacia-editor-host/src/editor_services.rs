use std::any::{Any, TypeId};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

use acacia_console::LogCollectorReceiver;
use acacia_editor::dock::controller::DockState;
use acacia_editor::play::{PlayChild, PlayViewport};
use acacia_editor::session::EditorSession;
use acacia_editor::state::ConsoleEntry;

use crate::background_work::BackgroundWorkCoordinator;
use crate::document_workflow::DocumentWorkflow;
use crate::editor_events::EditorEvents;
use crate::managed_editor::ManagedEditorDeclarations;
use crate::play_presentation::PlayPresentation;
use crate::project_window::ProjectWindowCoordinator;
use crate::render_coordinator::{RenderCoordinator, VIEWPORT_SETTLE_FRAME_REQUESTS};
use crate::viewport_input::ViewportInput;
use crate::world_view::WorldViews;
use crate::world_view::factory::create_headless_world_view;

mod asset_import;
mod asset_preview;
mod build_pipeline;
mod commands;
mod component_guis;
mod error;
mod extensions;
#[cfg(any(test, feature = "test-support"))]
pub mod fixture;
mod native_plugins;
mod offscreen;
mod overlays;
mod package_routes;
mod panel_providers;
mod pending;
mod player_build;
mod project_route;
pub(crate) mod rust_extensions;
mod settings_pages;
mod tools;
mod windows;

pub use error::{EditorServicesInitError, ExtensionServiceError};
pub use overlays::PresentedOverlay;
pub use settings_pages::PresentedSettingsPage;

/// The frontend supplies its renderer contexts and panel composition. Services
/// own the shared editor session and the workers that operate on it.
pub struct EditorServiceInputs {
    pub session: Rc<RefCell<EditorSession>>,
    pub managed_editor: Rc<RefCell<ManagedEditorDeclarations>>,
    pub dock: DockState,
    /// The World Views the editor links, or none.
    pub world_views: Option<WorldViews>,
    pub logs: LogCollectorReceiver,
}

pub struct EditorServices {
    pub(crate) agentic_board: std::sync::Arc<crate::agentic::Board>,
    #[cfg(test)]
    pub(crate) agentic_test_provider: RefCell<Option<Rc<dyn acacia_scripting_tools::AgenticProvider>>>,
    pub(crate) agentic_jobs: RefCell<crate::agentic::jobs::Jobs>,
    pub(crate) agentic_pumping: Cell<bool>,
    pub(crate) agentic_project: RefCell<Option<PathBuf>>,
    pub(crate) agentic_atomic: Cell<bool>,
    pub(crate) offscreen_renderers: std::cell::OnceCell<Result<(), String>>,
    session: Rc<RefCell<EditorSession>>,
    /// What the session publishes, read without building a snapshot.
    snapshots: acacia_editor::state::SnapshotHandle,
    managed_editor: Rc<RefCell<ManagedEditorDeclarations>>,
    project_windows: Rc<ProjectWindowCoordinator>,
    dock: Rc<RefCell<DockState>>,
    render: RenderCoordinator,
    background: BackgroundWorkCoordinator,
    thumbnails: crate::thumbnails::ThumbnailCache<std::sync::Arc<image::RgbaImage>>,
    play_presentation: PlayPresentation,
    #[cfg(any(test, feature = "test-support"))]
    pub editor_events: Rc<EditorEvents>,
    #[cfg(not(any(test, feature = "test-support")))]
    editor_events: Rc<EditorEvents>,
    viewport_input: Rc<RefCell<ViewportInput>>,
    documents: RefCell<DocumentWorkflow>,
    presentation: crate::presentation::SessionPresentation,
    input_focus: RefCell<crate::input_focus::InputFocus>,
    input_refresh: RefCell<Vec<acacia_editor::session::EditorRefreshHint>>,
    domains: RefCell<HashMap<TypeId, Rc<dyn Any>>>,
    extensions_active: Cell<bool>,
    extension_invocations: RefCell<crate::managed_editor::ExtensionInvocations>,
    pending_extension_reload: RefCell<Option<crate::builds::EditorExtensionReload>>,
    native_plugins: RefCell<native_plugins::NativePlugins>,
    /// The package editors linked into the editor, run for the project; an
    /// editor that links none has none.
    linked_editor: Option<Rc<dyn acacia_editor_rs::LinkedEditors>>,
    /// The package editors the running linked session was started with.
    linked_plugins: RefCell<std::collections::BTreeSet<String>>,
    /// The linked package editors' declarations from the last install, kept so
    /// live managed declaration refreshes compose cleanly with them.
    linked_declarations: RefCell<Option<ManagedEditorDeclarations>>,
    /// The last managed declaration revision processed (applied or rejected).
    managed_declaration_revision: Cell<u64>,
    /// True while the last seen managed declaration revision failed composition
    /// and the last good declarations remain in force.
    managed_declarations_rejected: Cell<bool>,
    /// True when live command dispatch already composed a newer managed
    /// declaration revision whose dock, tool, preview, and overlay refresh
    /// still waits for the next `refresh_managed_windows`.
    managed_declarations_surface_refresh_due: Cell<bool>,
    /// The windows each Rust provider had when a reload retired it.
    rust_window_reload:
        RefCell<std::collections::BTreeMap<crate::managed_editor::ExtensionProvider, serde_json::Value>>,
    rust_window_storage: RefCell<rust_extensions::persistence::RustWindowStorage>,
    /// Canonical key of the project whose linked Rust editors have loaded at
    /// least once since the project opened, so Initial vs Reload matches C#.
    rust_loaded_project: RefCell<Option<String>>,
    extension_windows: RefCell<windows::ExtensionWindows>,
    viewport_overlays: RefCell<overlays::ViewportOverlays>,
    settings_pages: RefCell<settings_pages::SettingsPages>,
    extension_tool: RefCell<tools::ExtensionTool>,
    /// The asset preview a provider holds, and the declared providers.
    asset_previews: RefCell<acacia_editor::presentation::preview::provider::AssetPreviewOwner>,
    /// Routes dispatched so far, to tell whether a managed callback changed
    /// the session.
    route_dispatches: Cell<u64>,
    build_request: Cell<bool>,
    /// Editor code ran from a delivery that could not refresh the managed
    /// windows; the next full delivery refreshes them.
    window_refresh_due: Cell<bool>,
    #[cfg(test)]
    managed_window_refreshes: Cell<usize>,
    /// The devices read for Play each frame.
    play_input: RefCell<Vec<Box<dyn crate::play_input::PlayInputPump>>>,
    /// Keeps headless tracing events flowing into this session's console until drop.
    _log_subscription: Option<acacia_console::ConsoleLogSubscription>,
    notifications: RefCell<Vec<crate::notifications::EditorNotification>>,
    shut_down: Cell<bool>,
}

impl EditorServices {
    pub(crate) fn take_notifications(&self) -> Vec<crate::notifications::EditorNotification> {
        std::mem::take(&mut *self.notifications.borrow_mut())
    }

    pub(crate) fn accepting_agentic(&self) -> bool {
        !self.agentic_stopping() && !self.extension_reload_pending()
    }
    pub(crate) fn agentic_stopping(&self) -> bool {
        self.shut_down.get() || self.agentic_board.closing()
    }
    pub(crate) fn extension_reload_pending(&self) -> bool {
        self.pending_extension_reload.borrow().is_some()
    }
    pub fn stop_requested(&self) -> bool {
        self.agentic_board.closing() && !self.agentic_jobs.borrow().pending()
    }
    pub(crate) fn uses_managed_extensions(&self) -> bool {
        self.extensions_active.get() && self.extension_invocations.borrow().uses_coreclr()
    }

    pub fn headless(mut session: EditorSession) -> Result<Self, EditorServicesInitError> {
        #[cfg(test)]
        crate::initialize_editor_registry();
        let (sender, logs) = acacia_console::LogCollector::channel();
        let subscription = crate::logs::subscribe_headless_logs(sender);
        let dock = DockState::new();
        let world_views = if crate::viewport_startup::session_supports_render(&session) {
            let renderer = || create_headless_world_view(1, 1);
            let mut views = WorldViews {
                viewport: renderer(),
                asset_preview: renderer(),
                game_view: renderer(),
                thumbnails: renderer(),
            };
            crate::startup::renderers::initialize_renderers(&mut session, &mut views, dock.user_paths());
            Some(views)
        } else {
            None
        };
        let mut services = Self::new(EditorServiceInputs {
            session: Rc::new(RefCell::new(session)),
            managed_editor: Rc::default(),
            dock,
            world_views,
            logs,
        })?;
        services._log_subscription = Some(subscription);
        services.agentic_board.set_headless(true);
        Ok(services)
    }

    pub fn new(inputs: EditorServiceInputs) -> Result<Self, EditorServicesInitError> {
        #[cfg(test)]
        crate::initialize_editor_registry();
        let project_windows = Rc::new(ProjectWindowCoordinator::from_installed_cli());
        let (visible, thumbnails) = inputs.world_views.map(WorldViews::split).unzip();
        {
            let mut session = inputs.session.borrow_mut();
            session.install_play_backend(PlayChild::new())?;
            // Play presents into textures the Game View samples where the
            // frames land, while the session can use them.
            if let Some(exporter) = visible.as_ref().and_then(|views| views.game_view.frame_slot_exporter()) {
                session.set_play_frame_exporter(exporter);
            }
            // The 3D previews render only through a World View that draws 3D.
            session.presentation_mut().renders_3d =
                visible.as_ref().is_some_and(|views| views.asset_preview.draws_3d());
            // User-scope settings are stored under the same user directories as
            // the dock layout.
            session.set_user_paths(inputs.dock.user_paths().cloned());
        }
        let render = RenderCoordinator::new(visible, VIEWPORT_SETTLE_FRAME_REQUESTS);
        let background = BackgroundWorkCoordinator::new(
            inputs.logs,
            thumbnails,
            &inputs.session.borrow(),
            Rc::clone(&project_windows),
        );
        let dock = Rc::new(RefCell::new(inputs.dock));
        let editor_events = Rc::new(EditorEvents::default());
        let play_presentation = PlayPresentation::new(&inputs.session, &render, &dock, &editor_events);
        let snapshots = inputs.session.borrow().snapshot_handle();
        let services = Self {
            agentic_board: Default::default(),
            #[cfg(test)]
            agentic_test_provider: RefCell::default(),
            agentic_jobs: RefCell::default(),
            agentic_pumping: Cell::new(false),
            agentic_project: RefCell::default(),
            agentic_atomic: Cell::new(false),
            offscreen_renderers: std::cell::OnceCell::new(),
            session: inputs.session,
            snapshots,
            managed_editor: inputs.managed_editor,
            project_windows,
            dock,
            render,
            background,
            thumbnails: crate::thumbnails::ThumbnailCache::new(std::sync::Arc::new),
            play_presentation,
            editor_events,
            viewport_input: Rc::default(),
            documents: RefCell::default(),
            presentation: crate::presentation::SessionPresentation::new(),
            input_focus: RefCell::default(),
            input_refresh: RefCell::default(),
            domains: RefCell::default(),
            extensions_active: Cell::new(false),
            extension_invocations: RefCell::default(),
            pending_extension_reload: RefCell::default(),
            native_plugins: RefCell::default(),
            linked_editor: None,
            linked_plugins: RefCell::default(),
            linked_declarations: RefCell::default(),
            managed_declaration_revision: Cell::new(0),
            managed_declarations_rejected: Cell::new(false),
            managed_declarations_surface_refresh_due: Cell::new(false),
            rust_window_reload: RefCell::default(),
            rust_window_storage: RefCell::default(),
            rust_loaded_project: RefCell::default(),
            extension_windows: RefCell::default(),
            viewport_overlays: RefCell::default(),
            settings_pages: RefCell::default(),
            extension_tool: RefCell::default(),
            asset_previews: RefCell::default(),
            route_dispatches: Cell::new(0),
            build_request: Cell::new(false),
            window_refresh_due: Cell::new(false),
            #[cfg(test)]
            managed_window_refreshes: Cell::new(0),
            play_input: RefCell::default(),
            _log_subscription: None,
            notifications: RefCell::default(),
            shut_down: Cell::new(false),
        };
        // Nothing holds input yet, so Play starts in an unfocused window.
        services.set_game_view_focus(false);
        Ok(services)
    }

    /// Run the package editors linked into this editor for each project
    /// that enables their packages.
    pub fn with_linked_editors(mut self, editors: Rc<dyn acacia_editor_rs::LinkedEditors>) -> Self {
        self.linked_editor = Some(editors);
        self
    }

    pub fn session(&self) -> &Rc<RefCell<EditorSession>> {
        &self.session
    }

    #[cfg(test)]
    pub(crate) fn managed_window_refreshes(&self) -> usize {
        self.managed_window_refreshes.get()
    }

    /// Whether any connected C#, Rust, or native subscriber currently listens
    /// for `kind`.
    pub(crate) fn has_event_subscribers(&self, kind: acacia_editor_protocol::events::EditorEventKind) -> bool {
        self.editor_events.has_subscribers(kind)
    }

    /// Advance the observed console sequence to the session's current tip when
    /// a new `ConsoleEntryReceived` subscriber attaches so backlog entries are
    /// not replayed.
    pub(crate) fn seed_console_event_sequence(&self) {
        if let Ok(session) = self.session.try_borrow() {
            self.editor_events.seed_console_sequence(&session);
        }
    }

    /// Reconcile profiler observation cursors with current `ProfilerFrameReceived`
    /// subscriptions. Returns `true` when observation just activated and seeded
    /// the active target's cursor so buffered frames are not replayed.
    pub(crate) fn sync_profiler_subscription(&self) -> bool {
        if !self
            .editor_events
            .has_subscribers(acacia_editor_protocol::events::EditorEventKind::ProfilerFrameReceived)
        {
            self.editor_events.clear_profiler_subscription();
            return false;
        }
        if self.editor_events.profiler_subscription_active() {
            return false;
        }
        let Ok(target) = self.session.try_borrow().map(|session| session.profiler_target()) else {
            return false;
        };
        self.editor_events
            .seed_profiler_viewport(self.render.latest_profiler_frame_number());
        if target != acacia_profiler::ProfilerTarget::EditorViewport {
            self.editor_events.seed_profiler_inspected(&self.session, target);
        }
        true
    }

    /// Drain the session-level refresh flag set by writes C# editor code served
    /// itself. When set, marks menu state and managed surfaces due for refresh.
    pub(crate) fn take_managed_refresh(&self) -> bool {
        if crate::managed_editor::live_host::take_managed_refresh() {
            self.editor_events.invalidate_menu_state();
            self.window_refresh_due.set(true);
            true
        } else {
            false
        }
    }

    /// Tell the loaded editor code what changed since it last heard. Call
    /// with no session borrow held and the live host entered.
    pub fn deliver_editor_events(self: &Rc<Self>) {
        self.take_managed_refresh();
        self.deliver_pending_editor_events();
        self.take_managed_refresh();
        if self.window_refresh_due.take() {
            if let Err(error) = self.refresh_managed_windows() {
                self.report_window_error(error.to_string());
            }
            self.refresh_viewport_overlays();
            self.refresh_settings_page();
        }
        self.sync_profiler_subscription();
        self.sync_settings_page();
        self.agentic_board.sample(&self.published());
    }

    /// The snapshot the session last published, with its version.
    pub(crate) fn published(&self) -> acacia_editor::state::PublishedSnapshot {
        self.snapshots.read()
    }

    /// Deliver where no `Rc` is at hand to refresh the managed windows
    /// with, as inside a route. The next [`Self::deliver_editor_events`]
    /// refreshes the windows the editor code changed.
    pub(crate) fn deliver_pending_editor_events(&self) {
        if self.editor_events.deliver(&self.session) {
            self.window_refresh_due.set(true);
        }
    }

    /// Observe newly recorded profiler frames for the active target so
    /// subscribers receive `ProfilerFrameReceived` even when the Profiler panel
    /// is closed. Does nothing when no code subscribes to `ProfilerFrameReceived`.
    /// Reuses `panel_update` when it already polled the same target cleanly on
    /// this tick.
    pub fn observe_profiler_events(&self, panel_update: Option<&crate::render_coordinator::tick::ProfilerPanelUpdate>) {
        if !self
            .editor_events
            .has_subscribers(acacia_editor_protocol::events::EditorEventKind::ProfilerFrameReceived)
        {
            self.editor_events.clear_profiler_subscription();
            return;
        }
        if self.sync_profiler_subscription() {
            return;
        }
        let target = self.session.borrow().profiler_target();
        match target {
            acacia_profiler::ProfilerTarget::EditorViewport => {
                self.editor_events.observe_viewport_profiler(&self.render);
            }
            acacia_profiler::ProfilerTarget::PlayMode | acacia_profiler::ProfilerTarget::Remote => {
                let panel_snapshot = panel_update
                    .filter(|update| update.target == target && update.target_note.is_none())
                    .map(|update| &update.snapshot);
                self.editor_events
                    .observe_inspected_profiler(&self.session, target, panel_snapshot);
            }
        }
    }

    /// Whether connected editor code needs remote profiler polling even while
    /// the Profiler panel is closed.
    pub(crate) fn observes_remote_profiler(&self) -> bool {
        if !self
            .editor_events
            .has_subscribers(acacia_editor_protocol::events::EditorEventKind::ProfilerFrameReceived)
        {
            return false;
        }
        let session = self.session.borrow();
        session.profiler_target() == acacia_profiler::ProfilerTarget::Remote
            && session.has_profiler_inspection_session(acacia_profiler::ProfilerTarget::Remote)
    }

    /// Start a player build of the selected target once its build
    /// preprocessors pass. Call with no session borrow held.
    pub fn start_player_build(&self, run: bool) -> crate::builds::ScriptBuildStart {
        self.background
            .start_player_build(&self.session, &self.editor_events, run)
    }

    /// Run the build postprocessors with how a player build ended. Call
    /// with no session borrow held.
    pub fn postprocess_player_build(&self, report: crate::builds::PlayerBuildReport) {
        self.editor_events.postprocess_build(report, &self.session);
    }

    /// Run the asset postprocessors with what an import changed. Call with
    /// no session borrow held.
    pub fn postprocess_assets(&self, changes: crate::import_watcher::ImportedAssetChanges) {
        for hook in acacia_editor_protocol::editor_registry().entries::<ImportObserver>() {
            (hook.changed)(self, &changes.changed_ids(), &changes.removed_ids());
        }
        self.editor_events.postprocess_assets(changes, &self.session);
    }

    /// Answer a request of code in the editor's process.
    pub fn dispatch(
        &self,
        host: &acacia_editor::host::EditorHost,
        metrics: crate::render_coordinator::tick::EditorSurfaceMetrics,
        request: &acacia_editor_protocol::EditorHostRequest,
    ) -> acacia_editor_protocol::EditorHostResponse {
        self.dispatch_from(host, metrics, request, crate::live_routes::RouteCaller::Code)
            .response
    }

    pub(crate) fn dispatch_from(
        &self,
        host: &acacia_editor::host::EditorHost,
        metrics: crate::render_coordinator::tick::EditorSurfaceMetrics,
        request: &acacia_editor_protocol::EditorHostRequest,
        caller: crate::live_routes::RouteCaller,
    ) -> crate::live_routes::RequestOutcome {
        if self.session.try_borrow_mut().is_err() {
            return acacia_editor_protocol::EditorHostResponse::error(
                acacia_editor_protocol::EditorHostErrorKind::State,
                "editor route dispatch cannot be reentered",
            )
            .into();
        }
        if self.agentic_pumping.get() && *self.agentic_project.borrow() != self.project_root() {
            return acacia_editor_protocol::EditorHostResponse::error(
                acacia_editor_protocol::EditorHostErrorKind::State,
                "The invocation's project changed; editor access is unavailable while its old task retires",
            )
            .into();
        }
        if self.agentic_atomic.get()
            && let Some(refusal) = crate::agentic::jobs::atomic_refusal(&request.api)
        {
            return acacia_editor_protocol::EditorHostResponse::error(
                acacia_editor_protocol::EditorHostErrorKind::State,
                refusal,
            )
            .into();
        }
        let _span = tracing::info_span!(
            target: "acacia::editor_host",
            "host_dispatch",
            api = %request.api,
        )
        .entered();
        self.route_dispatches.set(self.route_dispatches.get() + 1);
        let suppressing_console = self.session.borrow().is_suppressing_console_events();
        if !suppressing_console {
            self.background.drain_logs(&mut self.session.borrow_mut());
        }
        let version = self.snapshots.version();
        let dispatch = || crate::live_routes::dispatch_request(host, self, metrics, request, caller);
        // An invocation's steps are timed and named by the invocation.
        let mut outcome = if self.agentic_pumping.get() {
            dispatch()
        } else {
            self.agentic_board.timed(None, &request.api, dispatch)
        };
        let drained = if suppressing_console || self.session.borrow().is_suppressing_console_events() {
            0
        } else {
            self.background.drain_logs(&mut self.session.borrow_mut())
        };
        let hints = acacia_editor::protocol::refresh_hints(&outcome.response);
        // A query writes nothing and is answered from a snapshot the session
        // publishes for it. With no log drained since, that snapshot shows the
        // session as it is.
        let answered = (drained == 0 && self.snapshots.version() != version && is_query(&request.api))
            .then(|| self.snapshots.read().snapshot);
        let hints = match &answered {
            Some(snapshot) => self
                .render
                .refresh_from(&mut self.session.borrow_mut(), snapshot, &hints),
            None => self.render.refresh_editor(&mut self.session.borrow_mut(), &hints).hints,
        };
        outcome.response.refresh_hints = hints.iter().map(|hint| format!("{hint:?}")).collect();
        // A run's own steps end first, so that a job one starts is followed by
        // that run and not adopted.
        let adopted = !self.agentic_pumping.get() && crate::agentic::jobs::adopt_session_jobs(self);
        let shown = answered.is_some() && !adopted && hints.is_empty();
        // A query that wrote to the session would leave the panels stale until
        // something else publishes.
        #[cfg(any(test, feature = "test-support"))]
        if shown {
            assert!(
                self.session.borrow().snapshot_from_published_files() == *self.snapshots.read().snapshot,
                "the query {} changed the snapshot",
                request.api
            );
        }
        if !shown {
            self.session.borrow_mut().publish_snapshot();
        }
        outcome
    }

    /// Run an authoring command and refresh the renderer from what it changed.
    /// Call with no session borrow held.
    pub fn command(
        &self,
        job: impl FnOnce(&mut EditorSession) -> acacia_editor::session::EditorCommandResult,
    ) -> acacia_editor::session::EditorCommandResult {
        let mut session = self.session.borrow_mut();
        let mut result = job(&mut session);
        result.refresh_hints = self.render.refresh_editor(&mut session, &result.refresh_hints).hints;
        result
    }

    pub fn project_root(&self) -> Option<PathBuf> {
        let session = self.session.borrow();
        (!session.project_path().is_empty()).then(|| PathBuf::from(session.project_path()))
    }
    pub fn managed_editor(&self) -> &Rc<RefCell<ManagedEditorDeclarations>> {
        &self.managed_editor
    }
    pub fn project_windows(&self) -> &Rc<ProjectWindowCoordinator> {
        &self.project_windows
    }
    pub fn dock(&self) -> &Rc<RefCell<DockState>> {
        &self.dock
    }
    pub fn render(&self) -> &RenderCoordinator {
        &self.render
    }
    pub fn start_lighting_bake(
        &self,
        action: acacia_editor_protocol::routes::LightingBakeAction,
    ) -> Result<acacia_editor::session::EditorJobId, crate::lighting_bakes::LightingBakeError> {
        self.background
            .start_lighting_bake(&mut self.session.borrow_mut(), &self.render, action)
    }

    pub fn background(&self) -> &BackgroundWorkCoordinator {
        &self.background
    }
    pub(crate) fn thumbnails(&self) -> &crate::thumbnails::ThumbnailCache<std::sync::Arc<image::RgbaImage>> {
        &self.thumbnails
    }
    pub fn play_presentation(&self) -> &PlayPresentation {
        &self.play_presentation
    }
    pub fn viewport_input(&self) -> &Rc<RefCell<ViewportInput>> {
        &self.viewport_input
    }
    pub fn documents(&self) -> &RefCell<DocumentWorkflow> {
        &self.documents
    }
    pub(crate) fn presentation(&self) -> &crate::presentation::SessionPresentation {
        &self.presentation
    }
    pub fn input_focus(&self) -> &RefCell<crate::input_focus::InputFocus> {
        &self.input_focus
    }

    pub fn claim_input(
        &self,
        window: acacia_editor::dock::controller::DockWindow,
        context: crate::input_focus::InputContext,
    ) -> String {
        let (claim, previous) = self.input_focus.borrow_mut().claim(window, context);
        self.release_input_context(previous);
        if context == crate::input_focus::InputContext::Game {
            self.set_game_view_focus(true);
        }
        claim
    }

    pub fn release_input(
        &self,
        window: &acacia_editor::dock::controller::DockWindow,
        claim: &str,
    ) -> Option<crate::input_focus::InputContext> {
        let released = self.input_focus.borrow_mut().release(window, claim);
        self.release_input_context(released);
        released
    }

    pub fn clear_window_input(&self, window: &acacia_editor::dock::controller::DockWindow) {
        let released = self.input_focus.borrow_mut().clear_window(window);
        self.release_input_context(released);
    }

    fn release_input_context(&self, context: Option<crate::input_focus::InputContext>) {
        if context == Some(crate::input_focus::InputContext::Viewport) {
            self.abort_active_handle_drag_deferred();
            if let Some(result) = self
                .viewport_input
                .borrow_mut()
                .cancel_interaction(&mut self.session.borrow_mut(), &self.render)
            {
                self.input_refresh.borrow_mut().extend(result.refresh_hints);
            }
            // Losing the viewport ends a declared tool, as Escape does.
            self.give_up_tool();
        }
        if context != Some(crate::input_focus::InputContext::Game) {
            return;
        }
        self.set_game_view_focus(false);
        self.viewport_input
            .borrow_mut()
            .leave_game(&mut self.session.borrow_mut());
    }
    /// The Game View is the play window, so it is focused exactly while it
    /// holds the editor's input.
    fn set_game_view_focus(&self, focused: bool) {
        let mut session = self.session.borrow_mut();
        let viewport = PlayViewport {
            focused,
            ..session.play_viewport()
        };
        let _ = session.set_play_viewport(viewport);
    }
    /// Read `pump` for Play from now on.
    pub fn read_play_input(&self, pump: Box<dyn crate::play_input::PlayInputPump>) {
        self.play_input.borrow_mut().push(pump);
    }

    /// Forward what the devices read for Play did since the last call,
    /// whatever holds the editor's input.
    pub fn forward_play_input(&self) {
        for pump in self.play_input.borrow_mut().iter_mut() {
            pump.forward(&mut self.session.borrow_mut());
        }
    }

    pub fn take_input_refresh(&self) -> Vec<acacia_editor::session::EditorRefreshHint> {
        std::mem::take(&mut *self.input_refresh.borrow_mut())
    }
    pub fn domain<T: Default + 'static>(&self) -> Rc<T> {
        let mut domains = self.domains.borrow_mut();
        let value = domains
            .entry(TypeId::of::<T>())
            .or_insert_with(|| Rc::new(T::default()));
        Rc::clone(value)
            .downcast::<T>()
            .unwrap_or_else(|_| unreachable!("service domain key identifies its type"))
    }

    /// Stop event dispatch before calling this. It cancels background work and
    /// Play before releasing renderers, even if frontend callbacks still retain
    /// session handles. Repeated shutdown and Drop are harmless.
    pub fn shutdown(&self) {
        if self.shut_down.replace(true) {
            return;
        }
        self.play_presentation.cancel_build_check();
        let reports = self.background.shutdown();
        for report in reports {
            self.postprocess_player_build(report);
        }
        self.deliver_pending_editor_events();
        self.shutdown_extensions();
        let mut session = self.session.borrow_mut();
        if (session.play_session_state().can_stop() || session.play_backend_active())
            && let Err(error) = session.exit_play_mode()
        {
            session.push_console_entry(ConsoleEntry::error(format!("Play shutdown failed: {error}"), "play"));
        }
        self.render.shutdown();
    }
}

pub struct ImportObserver {
    pub changed: fn(&EditorServices, &[acacia_core::AssetId], &[acacia_core::AssetId]),
}

/// Whether `api` names a route that reads the session and writes nothing.
fn is_query(api: &str) -> bool {
    acacia_editor_protocol::routes::route_spec(api)
        .is_some_and(|spec| spec.kind == acacia_editor_protocol::routes::RouteKind::Query)
}

impl Drop for EditorServices {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
#[path = "tests/editor_services.rs"]
mod tests;
