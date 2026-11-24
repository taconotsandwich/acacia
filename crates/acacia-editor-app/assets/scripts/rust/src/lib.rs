#![forbid(unsafe_code)]

use acacia_editor_host::session_thread::SessionHandle;
use acacia_script_rs::{ScriptCtx, Update, script};
use acacia_ui::script::{UiActionEvent, UiPresentationCommands, UiPresentationSnapshot};
use acacia_ui_api::{UiActionPayloadData, UiDocumentInstanceId};
use acacia_window::{TextInputClaims, WindowCommands, WindowInputFrames, WindowMenus, Windows};
use dock::EditorDock;
use game_text::GameTextInput;
use platform::EditorPlatform;
use profiler::EditorProfiler;
use surfaces::{EditorSurfaces, SurfaceKind, SurfaceTarget};
use thumbnails::EditorThumbnails;
use workflow::EditorWorkflow;

mod actions;
#[cfg(feature = "editor-package-acacia-animation2d")]
mod animation;
pub mod authoring;
use authoring::EditorAuthoring;
mod activity;
mod asset_actions;
mod asset_browser;
mod asset_drag;
mod asset_preview;
mod asset_structure;
mod browser;
mod build;
mod collection_elements;
mod combo;
mod component_guis;
mod component_icons;
pub mod dock;
mod elements;
mod extension_keys;
mod follow_up;
pub mod game_text;
#[cfg(feature = "editor-package-acacia-graph")]
mod graph;
mod hierarchy;
mod inspector;
mod key_claims;
mod list_field;
pub mod managed_windows;
mod menus;
mod modal;
mod native_context;
mod notifications;
pub mod platform;
mod presentation;
pub mod profiler;
mod projects;
mod reference_field;
mod rename;
mod shell_commands;
mod shell_dock;
mod shell_keys;
mod shell_lifecycle;
mod shell_packages;
mod shell_presentation;
mod shell_surfaces;
mod slider;
pub mod surfaces;
pub mod thumbnails;
#[cfg(feature = "editor-package-acacia-timeline")]
mod timeline;
mod tree_drag;
mod tree_input;
mod viewport;
mod wheel;
pub mod workflow;

#[script(access(
    resource_read(
        SessionHandle,
        UiPresentationSnapshot,
        EditorProfiler,
        Windows,
        WindowInputFrames,
        TextInputClaims
    ),
    resource_write(
        UiPresentationCommands,
        EditorSurfaces,
        EditorWorkflow,
        EditorDock,
        EditorPlatform,
        EditorThumbnails,
        EditorAuthoring,
        WindowMenus,
        WindowCommands,
        GameTextInput
    ),
    event_read(UiActionEvent)
))]
#[derive(Default, Clone)]
pub struct EditorShell {
    document: Option<(UiDocumentInstanceId, u32)>,
    /// Whether the document is shown: it stays hidden until it is laid out
    /// for its window, so a window never opens on the unfilled markup.
    presented: bool,
    /// The session revision, viewport view and Game View camera status last
    /// presented.
    revision: u64,
    viewport_view: ((i32, bool), String),
    viewport_follows_game_camera_effects: bool,
    last_action: u64,
    elements: elements::Elements,
    workflow: EditorWorkflow,
    collections: acacia_ui::script::UiCollectionRows,
    inspector: inspector::Inspector,
    dock: dock::view::DockView,
    activity: activity::Activity,
    build: build::Build,
    profiler: profiler::Profiler,
    notifications: notifications::Notifications,
    menus: menus::Menus,
    native_context: Option<native_context::NativeContext>,
    native_menus: bool,
    pending_native_context: Option<UiActionEvent>,
    menu_text_focused: bool,
    projects: projects::Projects,
    authoring: EditorAuthoring,
    panel_focus: extension_keys::PanelFocus,
    managed_focus: Option<(String, u64)>,
    viewport: viewport::Viewport,
    asset_preview: asset_preview::AssetPreview,
    structure_authoring: asset_structure::authoring::Authoring,
    tree_drag: tree_drag::TreeDrag,
    rename: rename::Rename,
    hierarchy: hierarchy::Hierarchy,
    assets: asset_browser::AssetBrowser,
    asset_actions: asset_actions::AssetActions,
    asset_drag: asset_drag::AssetDrag,
    #[cfg(feature = "editor-package-acacia-timeline")]
    timeline: timeline::Timeline,
    #[cfg(feature = "editor-package-acacia-animation2d")]
    animation: animation::Animation,
    #[cfg(feature = "editor-package-acacia-graph")]
    graph: graph::Graph,
    follow_up: follow_up::FollowUp,
}

impl Update for EditorShell {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let Some(session) = cx.resource::<SessionHandle>().map(|handle| handle.clone()) else {
            return;
        };
        let canvas = cx.entity();
        let mut found = cx
            .resource::<UiPresentationSnapshot>()
            .map(|snapshot| self.elements.poll(&snapshot))
            .unwrap_or_default();
        if let Some(snapshot) = cx.resource::<UiPresentationSnapshot>() {
            found.extend(self.dock.poll(&snapshot));
            found.extend(self.profiler.poll(&snapshot));
            found.extend(self.activity.poll(&snapshot));
            found.extend(self.assets.poll(&snapshot));
            found.extend(self.viewport.tools.poll(&snapshot));
            found.extend(self.inspector.fields.poll(&snapshot));
            found.extend(self.inspector.picker_icons.poll(&snapshot));
            found.extend(self.hierarchy.icons.poll(&snapshot));
            self.poll_package_elements(&snapshot, &mut found);
            found.extend(self.menus.poll(&snapshot));
        }
        let dock_bounds = self.current_dock_bounds(cx);
        let mut settled = dock_bounds.is_some();
        let dock_frame = cx.resource_mut::<dock::EditorDock>().and_then(|mut dock| {
            let (window, bounds) = dock_bounds?;
            settled = window != 0
                || dock.main_tree.is_some()
                || dock.bounds.get(&window) == Some(&bounds)
                || !dock.frames.contains_key(&window);
            dock.reflow(window, bounds)
        });
        if dock_bounds.is_some()
            && !settled
            && !self.presented
            && let Some(mut commands) = cx.resource_mut::<UiPresentationCommands>()
        {
            self.follow_up
                .request(&mut commands, "the document shows once its dock fits");
        }
        self.update_surfaces(cx, &session, dock_frame.as_ref());
        let mut changed = cx
            .resource::<UiPresentationSnapshot>()
            .is_some_and(|snapshot| self.activity.observe(&snapshot, &self.elements));
        if dock_frame.as_ref().is_some_and(|frame| {
            !frame
                .leaves
                .iter()
                .any(|leaf| leaf.selected_panel == "assets")
        }) {
            changed |= self.assets.cancel(&session);
        }
        changed |= cx
            .resource::<UiPresentationSnapshot>()
            .is_some_and(|snapshot| self.asset_preview.observe(&snapshot, &self.elements));
        changed |= cx
            .resource::<UiPresentationSnapshot>()
            .is_some_and(|snapshot| self.inspector.observe(&snapshot, &self.elements));
        changed |= cx
            .resource::<UiPresentationSnapshot>()
            .is_some_and(|snapshot| {
                self.hierarchy
                    .icons
                    .observe(&snapshot, self.elements.get("hierarchy"))
            });
        let mut cancel_dock = false;
        if let (Some(snapshot), Some(frames)) = (
            cx.resource::<UiPresentationSnapshot>(),
            cx.resource::<WindowInputFrames>(),
        ) {
            cancel_dock = self.dock.lost_capture(&snapshot, &frames);
            changed |= self.observe_graph(&snapshot, &frames, &session, cx.elapsed());
            changed |= self
                .assets
                .observe(&snapshot, &frames, &self.elements, &session);
            changed |= self
                .tree_drag
                .observe(&snapshot, &frames, &self.elements, &session);
            changed |= self.asset_drag.observe(&snapshot, &frames, &session);
            changed |= self.observe_package_panels(
                &snapshot,
                &frames,
                dock_frame.as_ref(),
                &session,
                cx.elapsed(),
            );
        }
        if cancel_dock && let Some(mut dock) = cx.resource_mut::<EditorDock>() {
            changed |= self.dock.cancel(&mut dock);
        }
        let incoming = if dock_bounds.is_some_and(|(window, _)| window == 0) {
            cx.resource_mut::<EditorPlatform>()
                .map(|mut platform| std::mem::take(&mut platform.notifications))
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        changed |= self.notifications.update(cx.elapsed(), incoming);
        for result in session.take_submitted() {
            self.notifications
                .report(cx.elapsed(), actions::result(result));
            changed = true;
        }
        if let Some(authoring) = cx.resource::<EditorAuthoring>() {
            changed |= self.authoring != *authoring;
            self.authoring = authoring.clone();
        }
        let metrics = cx
            .resource::<EditorSurfaces>()
            .map(|surfaces| surfaces.metrics);
        let window = dock_bounds.map(|(window, _)| acacia_window::WindowId(window));
        let native_menus = cx
            .resource::<acacia_window::WindowMenus>()
            .is_some_and(|menus| menus.native());
        changed |= self.native_menus != native_menus;
        self.native_menus = native_menus;
        if let Some(window) = window {
            changed |= self.poll_native_context(cx, &session, window);
        }
        // A field of the editor's has the keyboard only while the UI claims
        // the window's text input: the game in a Game View that has the
        // keyboard may claim it too, and leaves the editor its shortcuts.
        let text_focused = window.is_some_and(|window| {
            cx.resource::<TextInputClaims>().is_some_and(|claims| {
                claims
                    .get(window, acacia_window::TextInputOwner::Ui)
                    .is_some()
            })
        });
        changed |= self.menu_text_focused != text_focused;
        self.menu_text_focused = text_focused;
        changed |= self.observe_panel_focus(cx, window);
        let (menu_changed, claimed) =
            self.menu_actions(cx, &session, window, text_focused, metrics);
        changed |= menu_changed;
        let now = cx.elapsed();
        let events: Vec<_> = cx.events::<UiActionEvent>().iter().cloned().collect();
        self.dock.begin_frame();
        for event in &events {
            if event.canvas != canvas || event.sequence() <= self.last_action {
                continue;
            }
            self.last_action = event.sequence();
            let committed = self.inspector.commit_before_press(event, &session);
            changed |= committed.is_some();
            self.notifications.report(now, committed.unwrap_or(Ok(())));
            // A context menu the platform shows instead is not the editor's
            // menu to run.
            let native = self.native_context_event(event, cx);
            changed |= !native
                && cx
                    .resource_mut::<UiPresentationCommands>()
                    .is_some_and(|mut commands| {
                        self.menus
                            .observe(event, &self.elements, &mut commands, now)
                    });
            if native {
                changed = true;
                continue;
            }
            #[cfg(feature = "editor-package-acacia-graph")]
            {
                changed |= self.graph.observe_event(event);
            }
            if let Some(result) = self.modal_event(event, cx, &session, metrics) {
                if let Some(mut dock) = cx.resource_mut::<EditorDock>() {
                    self.dock.cancel(&mut dock);
                }
                #[cfg(feature = "editor-package-acacia-graph")]
                {
                    self.graph.cancel(&session);
                }
                self.viewport.release(&session);
                self.asset_preview.cancel();
                self.tree_drag.cancel(&session);
                self.asset_drag.cancel();
                self.assets.cancel(&session);
                #[cfg(feature = "editor-package-acacia-animation2d")]
                {
                    self.animation.cancel(&session);
                }
                #[cfg(feature = "editor-package-acacia-timeline")]
                {
                    self.notifications
                        .report(cx.elapsed(), self.timeline.cancel(&session));
                }
                self.notifications.report(cx.elapsed(), result);
                changed = true;
                continue;
            }
            if let Some(result) = cx
                .resource::<UiPresentationSnapshot>()
                .and_then(|snapshot| {
                    self.asset_drag
                        .handle(event, &snapshot, &self.elements, &session)
                })
            {
                self.notifications.report(cx.elapsed(), result);
                changed = true;
                continue;
            }
            let viewport_result = cx
                .resource::<UiPresentationSnapshot>()
                .and_then(|snapshot| {
                    self.viewport.handle(
                        event,
                        dock_frame.as_ref().map(|frame| &frame.owner),
                        &snapshot,
                        &self.elements,
                        &session,
                    )
                });
            if let Some(result) =
                viewport_result.or_else(|| viewport::toolbar::handle(event, &session))
            {
                self.notifications.report(cx.elapsed(), result);
                changed = true;
                continue;
            }
            #[cfg(feature = "editor-package-acacia-graph")]
            let reference = self.graph.reference_field(event);
            #[cfg(not(feature = "editor-package-acacia-graph"))]
            let reference = None;
            #[cfg(feature = "editor-package-acacia-animation2d")]
            let reference = reference.or_else(|| self.animation.reference_field(event, &session));
            if let Some((field, anchor)) = reference {
                self.inspector.open_reference(field, anchor);
                changed = true;
                continue;
            }
            #[cfg(feature = "editor-package-acacia-graph")]
            {
                if let Some(result) = cx
                    .resource::<UiPresentationSnapshot>()
                    .and_then(|snapshot| {
                        self.graph.handle(
                            event,
                            dock_frame.as_ref().map(|frame| &frame.owner),
                            &snapshot,
                            &self.elements,
                            &session,
                            cx.elapsed(),
                        )
                    })
                {
                    self.notifications.report(cx.elapsed(), result);
                    changed = true;
                    continue;
                }
            }
            if let Some(result) = self.asset_actions.handle(event, &session, &self.elements) {
                self.notifications.report(cx.elapsed(), result);
                changed = true;
                continue;
            }
            let menu_handled =
                cx.resource_mut::<UiPresentationCommands>()
                    .is_some_and(|mut commands| {
                        self.menus
                            .handle(event, &self.elements, &mut commands, text_focused, now)
                    });
            self.run_menu_item(cx, &session, acacia_window::WindowId(event.window()));
            if menu_handled {
                changed = true;
                continue;
            }
            if cx
                .resource_mut::<EditorPlatform>()
                .is_some_and(|mut platform| {
                    projects::Projects::handle(event, &mut platform)
                        || self.inspector.open_help(event, &mut platform)
                })
            {
                changed = true;
                continue;
            }
            if self.notifications.handle(event) {
                changed = true;
                continue;
            }
            if let Some(UiActionPayloadData::Command(command)) = event.payload()
                && let Some(result) = self.command(command.action, cx, &session, metrics)
            {
                self.notifications.report(cx.elapsed(), result);
                changed = true;
                continue;
            }
            if let Some(result) = self.hierarchy.handle(event, &session, &self.elements) {
                self.notifications.report(cx.elapsed(), result);
                changed = true;
                continue;
            }
            if let Some(result) = cx
                .resource_mut::<EditorPlatform>()
                .and_then(|mut platform| self.profiler.handle(event, &session, &mut platform))
            {
                self.notifications.report(cx.elapsed(), result);
                changed = true;
                continue;
            }
            if cx
                .resource_mut::<dock::EditorDock>()
                .is_some_and(|mut dock| self.dock.handle(event, &mut dock))
            {
                changed = true;
                continue;
            }
            if let Some(result) = self
                .structure_authoring
                .handle(event, &session, &self.elements)
            {
                self.notifications.report(cx.elapsed(), result);
                changed = true;
                continue;
            }
            if let Some(result) = cx
                .resource::<UiPresentationSnapshot>()
                .and_then(|snapshot| {
                    self.tree_drag
                        .handle(event, &snapshot, &self.elements, &session)
                })
            {
                self.notifications.report(cx.elapsed(), result);
                changed = true;
                continue;
            }
            if cx
                .resource_mut::<UiPresentationCommands>()
                .is_some_and(|mut commands| asset_structure::cancel(event, &mut commands))
            {
                changed = true;
                continue;
            }
            if let Some(result) = self
                .rename
                .handle(event, &session)
                .or_else(|| tree_input::blank_click(event, &session))
                .or_else(|| browser::handle(event, &session))
                .or_else(|| {
                    self.assets
                        .handle(event, &session, &self.elements, cx.elapsed())
                })
                .or_else(|| asset_structure::handle(event, &session))
            {
                self.notifications.report(cx.elapsed(), result);
                changed = true;
                continue;
            }
            #[cfg(feature = "editor-package-acacia-animation2d")]
            {
                if let Some(result) =
                    self.animation
                        .preview_pointer(event, self.asset_preview.bounds(), &session)
                {
                    self.notifications.report(cx.elapsed(), result);
                    changed = true;
                    continue;
                }
            }
            if let Some(result) = self.asset_preview.handle(event, &session) {
                self.notifications.report(cx.elapsed(), result);
                changed = true;
                continue;
            }
            if let Some(result) = self.activity.handle(event, &session) {
                self.notifications.report(cx.elapsed(), result);
                changed = true;
                continue;
            }
            let build = {
                let snapshot = cx.resource::<UiPresentationSnapshot>();
                cx.resource::<EditorWorkflow>().and_then(|workflow| {
                    self.build
                        .handle(event, &session, &workflow, snapshot.as_deref())
                })
            };
            if let Some(result) = build {
                self.notifications.report(cx.elapsed(), result);
                changed = true;
                continue;
            }
            #[cfg(feature = "editor-package-acacia-timeline")]
            {
                if let Some(result) = self.timeline.handle(event, &session) {
                    self.notifications.report(cx.elapsed(), result);
                    changed = true;
                    continue;
                }
            }
            #[cfg(feature = "editor-package-acacia-animation2d")]
            {
                if let Some(result) = self.animation.handle(event, &session) {
                    self.notifications.report(cx.elapsed(), result);
                    changed = true;
                    continue;
                }
            }
            if let Some(result) =
                cx.resource_mut::<UiPresentationCommands>()
                    .and_then(|mut commands| {
                        self.inspector
                            .handle(event, &session, &self.elements, &mut commands)
                    })
            {
                self.notifications.report(cx.elapsed(), result);
                changed = true;
                continue;
            }
        }
        let modal_open = cx
            .resource::<EditorPlatform>()
            .is_some_and(|platform| platform.dialog_open || platform.new_project.open)
            || self.inspector.picker_open();
        if modal_open {
            self.pending_native_context = None;
            if let Some(mut dock) = cx.resource_mut::<EditorDock>() {
                changed |= self.dock.cancel(&mut dock);
            }
            #[cfg(feature = "editor-package-acacia-graph")]
            {
                changed |= self.graph.cancel(&session);
            }
            #[cfg(feature = "editor-package-acacia-animation2d")]
            {
                changed |= self.animation.cancel(&session);
            }
            #[cfg(feature = "editor-package-acacia-timeline")]
            {
                self.notifications
                    .report(cx.elapsed(), self.timeline.cancel(&session));
            }
            self.viewport.release(&session);
            self.asset_preview.cancel();
            changed |= self.tree_drag.cancel(&session);
            changed |= self.assets.cancel(&session);
        } else {
            changed |= self.open_native_context(cx, &session);
            changed |= self.keyboard(cx, &session, window, text_focused, claimed);
        }
        if let Some(mut commands) = cx.resource_mut::<WindowCommands>() {
            self.viewport.hold_cursor(&session, &mut commands);
        }
        let game_text = self.viewport.game_text_input(
            &session,
            cx.resource::<UiPresentationSnapshot>().as_deref(),
            cx.resource::<Windows>().as_deref(),
        );
        if let Some(mut text) = cx.resource_mut::<GameTextInput>() {
            text.set(game_text);
        }
        // Read once this frame's events have edited the dialog's draft: the
        // draft read before them would put the text from before this frame's
        // typing back into the field being typed in.
        changed |= cx
            .resource::<EditorPlatform>()
            .is_some_and(|platform| self.projects.observe(&platform));
        self.publish_shell(
            cx,
            &session,
            shell_presentation::PresentationFrame {
                found,
                changed,
                dock_frame,
                settled,
                window,
                text_focused,
            },
        );
        // Nothing but time dismisses a message or ends a flash, so the frame
        // that shows it is asked for ahead, as is the one a submenu opens on.
        let expiry = self.next_frame_expiry(now, &session);
        if let (Some(left), Some(mut commands)) =
            (expiry, cx.resource_mut::<UiPresentationCommands>())
        {
            commands.request_frame_after(std::time::Duration::from_secs_f64(left));
        }
        let follow_ups = self.follow_up.take();
        if let Some(mut platform) = cx.resource_mut::<EditorPlatform>() {
            platform.follow_ups = follow_ups;
        }
    }
}
