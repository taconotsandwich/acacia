use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

use acacia_editor::dock::{controller::WindowMenuEntry, solve::Layout};
use acacia_editor::state::EditorPanelSnapshot;
use image::RgbaImage;

use crate::{
    managed_editor::{EditorCodeTick, presentation::EditorDeclarationSnapshot},
    play_builds::PlayBuildPrompt,
    play_presentation::PlayBuildProgress,
    render_coordinator::tick::ProfilerPanelUpdate,
    viewport_contract::{PublishedSurface, ViewportViewMode},
};

use super::state::SessionState;

/// What the session thread hands the frontend after advancing on its own.
///
/// The surface images, the prompts and a request to close happen once and are
/// carried until the frontend takes them; everything else is the state the
/// session was in when the frame was made.
pub struct SessionFrame {
    /// The world viewport's view mode and whether its navigation overlay shows.
    pub viewport_view: (ViewportViewMode, bool),
    pub viewport_follows_game_camera_effects: bool,
    pub declarations: EditorDeclarationSnapshot,
    pub world_frame: Option<PublishedSurface>,
    pub asset_preview: Option<AssetPreviewPicture>,
    pub game_view_frame: Option<PublishedSurface>,
    /// What the Game View camera reported when the Game View last rendered.
    pub game_view_camera_status: Option<String>,
    pub profiler: Option<ProfilerPanelUpdate>,
    pub is_building: bool,
    /// Play is waiting on the user to decide whether to rebuild first.
    pub rebuild_prompt: Option<PlayBuildPrompt>,
    /// User closes waiting for a Save, Discard or Cancel answer.
    pub window_close_prompts: Vec<crate::managed_editor::WindowClosePrompt>,
    /// Notifications emitted by the session since the last frame.
    pub notifications: Vec<crate::notifications::EditorNotification>,
    /// The session's close route asked for the editor to close.
    pub close_requested: bool,
    /// Typed DOM writes editor code on the session thread recorded since the
    /// last frame, oldest first, for the frontend to apply to its UI world
    /// before layout.
    pub presentation: Vec<crate::presentation::EditorDomOp>,
}

impl SessionFrame {
    /// The state this frame reports, to tell whether it says anything new.
    pub(super) fn facts(&self) -> FrameFacts {
        FrameFacts {
            viewport_view: self.viewport_view,
            viewport_follows_game_camera_effects: self.viewport_follows_game_camera_effects,
            declarations: self.declarations.clone(),
            is_building: self.is_building,
            profiler: self.profiler.as_ref().map(ProfilerView::of),
        }
    }

    /// Whether this frame carries a surface image, which would be lost if
    /// the frontend never took it. An image only has to be drawn: the panels
    /// around it show nothing new.
    pub(super) fn carries_images(&self) -> bool {
        self.world_frame.is_some() || self.asset_preview.is_some() || self.game_view_frame.is_some()
    }

    /// Fold in a frame the frontend has not taken yet: this frame's state
    /// wins, and what happened only in the older one is kept.
    pub(super) fn absorb(self, older: Self) -> Self {
        Self {
            world_frame: self.world_frame.or(older.world_frame),
            asset_preview: self.asset_preview.or(older.asset_preview),
            game_view_frame: self.game_view_frame.or(older.game_view_frame),
            game_view_camera_status: self.game_view_camera_status.or(older.game_view_camera_status),
            profiler: self.profiler.or(older.profiler),
            rebuild_prompt: self.rebuild_prompt.or(older.rebuild_prompt),
            window_close_prompts: older
                .window_close_prompts
                .into_iter()
                .chain(self.window_close_prompts)
                .collect(),
            notifications: older.notifications.into_iter().chain(self.notifications).collect(),
            close_requested: self.close_requested || older.close_requested,
            presentation: older.presentation.into_iter().chain(self.presentation).collect(),
            ..self
        }
    }
}

/// What the Asset Preview shows: a frame its renderer drew, or an image asset
/// decoded from its file, which no renderer draws.
pub enum AssetPreviewPicture {
    Rendered(PublishedSurface),
    Image(Arc<RgbaImage>),
}

/// One session tick: the frame it made, and whether background work changed
/// anything the panels show that the snapshot does not carry, such as a
/// rendered thumbnail.
pub(super) struct Tick {
    pub(super) frame: SessionFrame,
    pub(super) refreshed: bool,
    /// A visible overriding window reached its requested update interval.
    pub(super) windows_updated: bool,
    /// What the C# editor code's tick left behind.
    pub(super) editor_code: EditorCodeTick,
    /// When the session next has work that no message and no wake brings:
    /// the time of this tick while something is under way, a later time when
    /// only a timer runs, `None` when the session is at rest.
    pub(super) due: Option<Instant>,
}

/// The state a [`SessionFrame`] reports, comparable between ticks.
pub(super) struct FrameFacts {
    viewport_view: (ViewportViewMode, bool),
    viewport_follows_game_camera_effects: bool,
    declarations: EditorDeclarationSnapshot,
    is_building: bool,
    profiler: Option<ProfilerView>,
}

impl FrameFacts {
    /// Whether the profiler panel would show the same of both.
    pub(super) fn same_profiler(&self, other: &Self) -> bool {
        self.profiler == other.profiler
    }

    /// Whether every panel but the profiler would show the same of both.
    pub(super) fn same_besides_profiler(&self, other: &Self) -> bool {
        self.viewport_view == other.viewport_view
            && self.viewport_follows_game_camera_effects == other.viewport_follows_game_camera_effects
            && self.declarations == other.declarations
            && self.is_building == other.is_building
    }
}

/// What the profiler panel shows of an update: which frames it lists and which
/// one it details.
#[derive(PartialEq)]
struct ProfilerView {
    target: acacia_profiler::ProfilerTarget,
    enabled: bool,
    gpu_profiling: bool,
    detail_level: acacia_profiler::ProfilerDetailLevel,
    follow_live: bool,
    frames: usize,
    newest: Option<u64>,
    detail: Option<u64>,
    counters: usize,
    gauges: usize,
    target_note: Option<String>,
}

impl ProfilerView {
    fn of(update: &ProfilerPanelUpdate) -> Self {
        Self {
            target: update.target,
            enabled: update.enabled,
            gpu_profiling: update.config.gpu_profiling,
            detail_level: update.config.detail_level,
            follow_live: update.follow_live,
            frames: update.snapshot.summaries.len(),
            newest: update.snapshot.summaries.last().map(|summary| summary.frame_number),
            detail: update
                .snapshot
                .selected_frame
                .as_ref()
                .map(|detail| detail.frame_number),
            counters: update.counters.len(),
            gauges: update.gauges.len(),
            target_note: update.target_note.clone(),
        }
    }
}

#[derive(PartialEq)]
struct FloatingDockView {
    id: String,
    title: String,
    min_size: Option<[f32; 2]>,
    max_size: Option<[Option<f32>; 2]>,
}

/// What the frontend draws of the dock: the solved layout, the Window menu,
/// managed minimum sizes and the floating panels, comparable between messages.
#[derive(PartialEq)]
pub(super) struct DockView {
    layout: Layout,
    menu: Vec<WindowMenuEntry>,
    min_sizes: BTreeMap<String, [f32; 2]>,
    floating: Vec<FloatingDockView>,
}

impl SessionState {
    /// The dock as the frontend would draw it now, while the editor is live.
    /// The frontend solves the layout before it draws too, so solving it here
    /// changes nothing it would see.
    pub(super) fn dock_view(&self) -> Option<DockView> {
        let mut dock = self.services()?.dock().borrow_mut();
        dock.resolve();
        let floating = dock
            .floating_panels()
            .into_iter()
            .map(|id| FloatingDockView {
                title: dock.title_for(&id),
                min_size: dock.panel_min_size(&id),
                max_size: dock.panel_max_size(&id),
                id,
            })
            .collect();
        Some(DockView {
            layout: dock.layout().clone(),
            menu: dock.window_menu_entries(),
            min_sizes: dock.managed_min_sizes(),
            floating,
        })
    }

    /// Advance the visible surfaces and background work once, at the surface
    /// sizes the frontend last reported. `published` is the snapshot the
    /// session last published, which is current: whatever changes the
    /// session publishes before its message is answered, and a tick
    /// publishes only when one of its steps reports a change.
    pub(super) fn tick(&mut self, published: &EditorPanelSnapshot) -> Option<Tick> {
        self.tick_at(published, Instant::now())
    }

    pub(super) fn tick_at(&mut self, published: &EditorPanelSnapshot, now: Instant) -> Option<Tick> {
        let Self::Live { services, metrics } = self else {
            return None;
        };
        let metrics = metrics.get();
        // Each step below says whether it changed the session. A Play step
        // publishes what it changed itself, and the render tick reports the
        // running world it read for a panel that came to show it.
        let mut changed = false;
        // A panel mounted or unmounted in the dock has its extension window
        // opened or closed here. That runs the window's managed OnEnable or
        // OnDisable, which may change the session.
        if !services.extension_windows_settled() {
            changed = true;
            if services.sync_extension_windows()
                && let Err(error) = services.dock().borrow().save()
            {
                services
                    .session()
                    .borrow_mut()
                    .push_console_entry(acacia_editor::state::ConsoleEntry::error(
                        format!("Failed to save dock layout: {error}"),
                        "dock",
                    ));
            }
        }
        let windows_updated = services.update_extension_windows(now);
        changed |= windows_updated;
        // C# editor code runs its delayed calls and update handlers, and
        // resumes what it awaited, here, on the thread that owns it. What it
        // left behind says when the code has work at the next tick.
        let (code_changed, editor_code) = services.tick_editor_code();
        changed |= code_changed;
        // A viewport that opened or closed has its overlays created or
        // destroyed here, which runs their managed OnCreated or OnWillBeDestroyed.
        if !services.viewport_overlays_settled() {
            changed = true;
            services.sync_viewport_overlays();
        }
        // The Inspector showing a component whose type has an editor has the
        // editor build its GUI here, which runs its managed CreateInspectorGui
        // and may change the session.
        if !services.component_editor_guis_settled() {
            changed = true;
            services.sync_component_editor_guis();
        }
        // The managed session follows the active tool, which runs a declared
        // tool's OnActivated or OnWillBeDeactivated, and the active tool draws
        // before the viewport renders. Either may change the session.
        changed |= services.sync_active_tool();
        changed |= services.draw_extension_tool();
        // The provider preview follows the selection, the project and the
        // panel, which runs the provider's code.
        changed |= services.sync_asset_preview(published);
        // What the devices did reaches the game before Play steps this tick.
        services.forward_play_input();
        services.sync_profiler_subscription();
        let render = services.render().tick_visible(
            &mut services.session().borrow_mut(),
            published,
            &services.dock().borrow(),
            &services.viewport_input().borrow(),
            metrics,
            now,
        );
        // A panel that came to show the running world read it from the session.
        changed |= render.play_world_changed || render.play_input_changed;
        // The game a panel inspects connects and drops on a thread of its own.
        changed |= services.session().borrow().follow_inspection_session();
        // A dead play backend has already stopped. Finish its hooks while the
        // old editor code is still loaded, before any background reload.
        changed |= services.play_presentation().restore_tab_after_play();
        let mut background = services.background().tick(
            &mut services.session().borrow_mut(),
            services.render(),
            services.thumbnails(),
            now,
        );
        services
            .background()
            .complete_script_builds(&mut background, services.session(), services.play_presentation());
        background.builds.complete_player_builds(services);
        services.observe_profiler_events(render.profiler.as_ref());
        services.deliver_editor_events();
        background.builds.complete_extensions(services);
        services.postprocess_assets(std::mem::take(&mut background.imported_assets));
        let surface = crate::game_view_metrics::game_view_surface_metrics(
            metrics.game_view,
            metrics.world,
            services.play_presentation().game_view_size(),
        );
        services
            .play_presentation()
            .complete_build_update(&mut background.builds, surface);
        let play_build = services
            .play_presentation()
            .advance_build_check(services.background(), surface)
            .map_err(|error| error.to_string());
        // Background work names what it changed in refresh hints, and a play
        // build check that moved on has entered play or started a build.
        changed |= !background.refresh_hints.is_empty()
            || !background.builds.refresh_hints.is_empty()
            || !matches!(play_build, Ok(PlayBuildProgress::Waiting | PlayBuildProgress::Idle));
        for (error, source) in [
            (render.surfaces.play_error.as_deref(), "play"),
            (render.surfaces.viewport_error.as_deref(), "viewport"),
            (render.surfaces.asset_preview_error.as_deref(), "asset preview"),
            (play_build.as_ref().err().map(String::as_str), "play"),
        ] {
            if let Some(error) = error {
                changed = true;
                services
                    .session()
                    .borrow_mut()
                    .push_console_entry(acacia_editor::state::ConsoleEntry::error(error, source));
            }
        }
        for error in &render.surfaces.gizmo_errors {
            changed = true;
            services
                .session()
                .borrow_mut()
                .push_console_entry(acacia_editor::state::ConsoleEntry::error(error, "gizmos"));
        }
        if changed {
            services.session().borrow_mut().publish_snapshot();
        } else {
            // A step that changed the session without saying so would leave
            // the panels stale until something else publishes. The session
            // is compared with what is published now, which a Play step of
            // this tick may have published. What the snapshot shows from
            // files is taken from the published one: another program writing
            // one is no such step, and background work reports it once it
            // reads the file again.
            #[cfg(any(test, feature = "test-support"))]
            {
                let session = services.session().borrow();
                assert!(
                    session.snapshot_from_published_files() == *services.published().snapshot,
                    "a tick that reported no change changed the snapshot"
                );
            }
        }
        // What is under way and tells nobody when it moves has the session
        // tick on: a tick that changed something, C# editor code that ran
        // (the windows it changed are refreshed after the tick and shown by
        // the next) or has an update handler, a game in Play, a surface that
        // rendered or was asked for frames since, the profiler following
        // another process, the check of the builds Play waits for, and what
        // the services hold. Background work says for itself when it is next
        // due. Everything else reaches the thread as a message or a wake.
        let under_way = changed
            || editor_code.ran
            || editor_code.updates_subscribed
            || services.session().borrow().play_session_state().is_active()
            || render.surfaces.renderer_advanced
            || services.render().frames_asked_since_drive()
            || render
                .profiler
                .as_ref()
                .is_some_and(|update| update.target != acacia_profiler::ProfilerTarget::EditorViewport)
            || services.observes_remote_profiler()
            || matches!(play_build, Ok(PlayBuildProgress::Waiting))
            || services.has_pending_work();
        let due = if under_way {
            Some(now)
        } else {
            services.background().due(now)
        };
        let surfaces = render.surfaces;
        let asset_preview = match (surfaces.asset_preview_frame, surfaces.asset_preview_image) {
            (Some(frame), _) => Some(AssetPreviewPicture::Rendered(frame)),
            (None, Some(asset)) => services
                .thumbnails()
                .image_preview_for(&asset, &published.project_path)
                .map(AssetPreviewPicture::Image),
            (None, None) => None,
        };
        Some(Tick {
            refreshed: !background.refresh_hints.is_empty(),
            windows_updated,
            editor_code,
            due,
            frame: SessionFrame {
                viewport_view: services.render().viewport_view_state(),
                viewport_follows_game_camera_effects: services.render().follows_game_camera_effects(),
                declarations: EditorDeclarationSnapshot::from_services(services),
                world_frame: surfaces.world_frame,
                asset_preview,
                game_view_frame: surfaces.game_view_frame,
                game_view_camera_status: surfaces.game_view_camera_status,
                profiler: render.profiler,
                is_building: background.is_building,
                rebuild_prompt: match play_build {
                    Ok(PlayBuildProgress::Prompt(prompt)) => Some(prompt),
                    _ => None,
                },
                window_close_prompts: services.take_window_close_prompts(),
                notifications: services.take_notifications(),
                close_requested: services.agentic_board.take_window_close(),
                presentation: services.presentation().take(),
            },
        })
    }
}
