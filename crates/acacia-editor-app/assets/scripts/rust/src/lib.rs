use acacia_editor_host::session_thread::SessionHandle;
use acacia_script_rs::{script, ScriptCtx, Update};
use acacia_ui::script::{UiActionEvent, UiPresentationCommands, UiPresentationSnapshot};
use acacia_ui_api::{UiActionPayloadData, UiDocumentInstanceId};
use acacia_window::{WindowInputFrames, WindowMenus, Windows};
use dock::EditorDock;
use platform::EditorPlatform;
use profiler::EditorProfiler;
use surfaces::{EditorSurfaces, SurfaceKind, SurfaceTarget};
use thumbnails::EditorThumbnails;
use workflow::EditorWorkflow;

mod actions;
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
pub mod dock;
mod elements;
mod graph;
mod hierarchy;
mod inspector;
mod menus;
mod modal;
mod native_context;
mod notifications;
pub mod platform;
mod presentation;
pub mod profiler;
mod projects;
mod rename;
mod shell_commands;
mod shell_presentation;
mod shell_surfaces;
mod slider;
pub mod surfaces;
pub mod thumbnails;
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
        EditorAuthoring
    ),
    resource_write(
        UiPresentationCommands,
        EditorSurfaces,
        EditorWorkflow,
        EditorDock,
        EditorPlatform,
        EditorThumbnails,
        WindowMenus
    ),
    event_read(UiActionEvent)
))]
#[derive(Default, Clone)]
pub struct EditorShell {
    document: Option<(UiDocumentInstanceId, u32)>,
    /// Whether the document is shown: it stays hidden until it is laid out
    /// for its window, so a window never opens on the unfilled markup.
    presented: bool,
    /// The session revision and viewport view last presented.
    revision: u64,
    viewport_view: (i32, bool),
    last_action: u64,
    elements: elements::Elements,
    workflow: EditorWorkflow,
    collections: acacia_ui::script::UiCollectionRows,
    inspector: inspector::Inspector,
    dock: dock::view::DockView,
    activity: activity::Activity,
    profiler: profiler::Profiler,
    notifications: notifications::Notifications,
    menus: menus::Menus,
    native_context: Option<native_context::NativeContext>,
    native_menus: bool,
    pending_native_context: Option<UiActionEvent>,
    menu_text_focused: bool,
    projects: projects::Projects,
    authoring: EditorAuthoring,
    viewport: viewport::Viewport,
    asset_preview: asset_preview::AssetPreview,
    structure_authoring: asset_structure::authoring::Authoring,
    tree_drag: tree_drag::TreeDrag,
    tree_input: tree_input::TreeInput,
    rename: rename::Rename,
    hierarchy: hierarchy::Hierarchy,
    assets: asset_browser::AssetBrowser,
    asset_actions: asset_actions::AssetActions,
    asset_drag: asset_drag::AssetDrag,
    timeline: timeline::Timeline,
    animation: animation::Animation,
    graph: graph::Graph,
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
            found.extend(self.assets.poll(&snapshot));
            found.extend(self.inspector.fields.poll(&snapshot));
            found.extend(self.timeline.poll(&snapshot));
            found.extend(self.animation.poll(&snapshot));
            found.extend(self.graph.poll(&snapshot));
        }
        let dock_bounds = cx
            .resource::<UiPresentationSnapshot>()
            .and_then(|snapshot| {
                let rect = snapshot
                    .element(self.elements.get("dock-area")?)?
                    .rect
                    .get()?;
                Some((
                    rect.window,
                    [rect.x, rect.y, rect.width.get(), rect.height.get()],
                ))
            });
        // The host lays a window's dock out for the area reported the frame
        // before, so the layout fits once that area stops moving, or at once
        // when the host keeps no dock for the window.
        let mut settled = dock_bounds.is_some();
        let dock_frame = cx.resource_mut::<dock::EditorDock>().and_then(|mut dock| {
            let (window, bounds) = dock_bounds?;
            let previous = dock.bounds.insert(window, bounds);
            let frame = dock.frames.get(&window).cloned();
            settled = frame.is_none() || previous == Some(bounds);
            frame
        });
        // A host that draws on demand would wait for input before the frame
        // that shows the document, so that frame is asked for here.
        if dock_bounds.is_some() && !settled && !self.presented {
            if let Some(mut commands) = cx.resource_mut::<UiPresentationCommands>() {
                commands.request_frame_after(std::time::Duration::ZERO);
            }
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
            .is_some_and(|snapshot| self.inspector.fields.observe(&snapshot, &self.elements));
        let mut cancel_dock = false;
        if let (Some(snapshot), Some(frames)) = (
            cx.resource::<UiPresentationSnapshot>(),
            cx.resource::<WindowInputFrames>(),
        ) {
            cancel_dock = self.dock.lost_capture(&snapshot, &frames);
            changed |=
                self.graph
                    .observe(&snapshot, &frames, &self.elements, &session, cx.elapsed());
            changed |= self
                .assets
                .observe(&snapshot, &frames, &self.elements, &session);
            changed |= self
                .tree_drag
                .observe(&snapshot, &frames, &self.elements, &session);
            changed |= self.asset_drag.observe(&snapshot, &frames, &session);
            let visible = dock_frame.as_ref().is_some_and(|frame| {
                frame
                    .leaves
                    .iter()
                    .any(|leaf| leaf.selected_panel == "timeline")
            });
            if let Some(result) =
                self.timeline
                    .observe(&snapshot, &frames, &self.elements, visible, &session)
            {
                self.notifications.report(cx.elapsed(), result);
                changed = true;
            }
            let visible = dock_frame.as_ref().is_some_and(|frame| {
                frame
                    .leaves
                    .iter()
                    .any(|leaf| leaf.selected_panel == "animation")
            });
            changed |=
                self.animation
                    .observe(&snapshot, &frames, &self.elements, visible, &session);
        }
        if cancel_dock {
            if let Some(mut dock) = cx.resource_mut::<EditorDock>() {
                changed |= self.dock.cancel(&mut dock);
            }
        }
        let incoming = if dock_bounds.is_some_and(|(window, _)| window == 0) {
            cx.resource_mut::<EditorPlatform>()
                .map(|mut platform| std::mem::take(&mut platform.notifications))
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        changed |= self.notifications.update(cx.elapsed(), incoming);
        changed |= cx
            .resource::<EditorPlatform>()
            .is_some_and(|platform| self.projects.observe(&platform));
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
        let text_focused = window
            .and_then(|window| {
                cx.resource::<acacia_window::Windows>()
                    .and_then(|windows| windows.get(window).map(|state| state.text_input_enabled))
            })
            .unwrap_or(false);
        changed |= self.menu_text_focused != text_focused;
        self.menu_text_focused = text_focused;
        let menu_actions = window
            .and_then(|window| {
                cx.resource_mut::<acacia_window::WindowMenus>()
                    .map(|mut menus| menus.take_actions(window))
            })
            .unwrap_or_default();
        for action in menu_actions {
            if cx
                .resource::<EditorPlatform>()
                .is_some_and(|platform| platform.dialog_open || platform.new_project.open)
                || self.inspector.picker_open()
                || cx
                    .resource::<EditorWorkflow>()
                    .is_some_and(|workflow| workflow.rebuild.is_some())
            {
                continue;
            }
            if let Some(result) = authoring::execute(&action, &session) {
                self.notifications.report(cx.elapsed(), result);
                changed = true;
                continue;
            }
            if let Some(path) = action.strip_prefix("recent:") {
                if let Some(mut platform) = cx.resource_mut::<EditorPlatform>() {
                    if !platform.dialog_open && !platform.new_project.open {
                        platform
                            .requests
                            .push(platform::PlatformRequest::OpenRecentProject(path.into()));
                    }
                }
                changed = true;
                continue;
            }
            if let Some(window) = window {
                let dock_action = action
                    .strip_prefix("panel:")
                    .map(|panel| dock::DockAction::Toggle(panel.into()))
                    .or_else(|| (action == "reset-layout").then_some(dock::DockAction::Reset));
                if let Some(action) = dock_action {
                    if let Some(mut dock) = cx.resource_mut::<EditorDock>() {
                        dock.requests.push(dock::DockRequest {
                            window: window.0,
                            action,
                        });
                    }
                    changed = true;
                    continue;
                }
            }
            if let Some(result) = self.command(
                acacia_ui_api::UiActionId::from_name(&action),
                cx,
                &session,
                metrics,
            ) {
                self.notifications.report(cx.elapsed(), result);
                changed = true;
            }
        }
        let events: Vec<_> = cx.events::<UiActionEvent>().iter().cloned().collect();
        self.dock.begin_frame();
        for event in &events {
            if event.canvas != canvas || event.sequence() <= self.last_action {
                continue;
            }
            self.last_action = event.sequence();
            changed |= self.tree_input.observe_event(event, &session);
            if self.native_context_event(event, cx) {
                changed = true;
                continue;
            }
            changed |= self.graph.observe_event(event);
            if let Some(result) = self.modal_event(event, cx, &session, metrics) {
                if let Some(mut dock) = cx.resource_mut::<EditorDock>() {
                    self.dock.cancel(&mut dock);
                }
                self.graph.cancel(&session);
                self.viewport.release(&session);
                self.asset_preview.cancel();
                self.tree_drag.cancel(&session);
                self.asset_drag.cancel();
                self.assets.cancel(&session);
                self.animation.cancel(&session);
                self.notifications
                    .report(cx.elapsed(), self.timeline.cancel(&session));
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
            if let Some(result) = self.asset_context_event(event, cx, &session) {
                self.notifications.report(cx.elapsed(), result);
                changed = true;
                continue;
            }
            let menu_handled =
                cx.resource_mut::<UiPresentationCommands>()
                    .is_some_and(|mut commands| {
                        self.menus
                            .handle(event, &self.elements, &mut commands, text_focused)
                    });
            if let Some((action, menu_text_focused)) = self.menus.take_action() {
                if let Some(mut menus) = cx.resource_mut::<acacia_window::WindowMenus>() {
                    menus.activate(
                        acacia_window::WindowId(event.window()),
                        &action,
                        menu_text_focused,
                    );
                }
            }
            if menu_handled {
                changed = true;
                continue;
            }
            if cx
                .resource_mut::<EditorPlatform>()
                .is_some_and(|mut platform| projects::Projects::handle(event, &mut platform))
            {
                changed = true;
                continue;
            }
            if self.notifications.handle(event) {
                changed = true;
                continue;
            }
            if let Some(UiActionPayloadData::Command(command)) = event.payload() {
                if let Some(result) = self.command(command.action, cx, &session, metrics) {
                    self.notifications.report(cx.elapsed(), result);
                    changed = true;
                    continue;
                }
            }
            if let Some(result) =
                cx.resource_mut::<UiPresentationCommands>()
                    .and_then(|mut commands| {
                        self.hierarchy
                            .handle(event, &session, &self.elements, &mut commands)
                    })
            {
                if self.hierarchy.take_component_picker() {
                    self.inspector.open_components();
                }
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
            if let Some(result) =
                cx.resource_mut::<UiPresentationCommands>()
                    .and_then(|mut commands| {
                        self.structure_authoring.handle(
                            event,
                            &session,
                            &self.elements,
                            &mut commands,
                        )
                    })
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
            if let Some(result) = self
                .rename
                .handle(event, &session)
                .or_else(|| tree_input::TreeInput::blank_click(event, &session))
                .or_else(|| browser::handle(event, &session))
                .or_else(|| self.assets.handle(event, &session, cx.elapsed()))
                .or_else(|| asset_structure::handle(event, &session))
                .or_else(|| self.asset_preview.handle(event, &session))
            {
                self.notifications.report(cx.elapsed(), result);
                changed = true;
                continue;
            }
            if let Some(result) = self.activity.handle(event, &session) {
                self.notifications.report(cx.elapsed(), result);
                changed = true;
                continue;
            }
            if let Some(result) = cx
                .resource::<EditorWorkflow>()
                .and_then(|workflow| build::handle(event, &session, &workflow))
            {
                self.notifications.report(cx.elapsed(), result);
                changed = true;
                continue;
            }
            if let Some(result) = self.timeline.handle(event, &session) {
                self.notifications.report(cx.elapsed(), result);
                changed = true;
                continue;
            }
            if let Some(result) = self.animation.handle(event, &session) {
                self.notifications.report(cx.elapsed(), result);
                changed = true;
                continue;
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
            || self.inspector.picker_open()
            || cx
                .resource::<EditorWorkflow>()
                .is_some_and(|workflow| workflow.rebuild.is_some());
        if modal_open {
            self.pending_native_context = None;
            if let Some(mut dock) = cx.resource_mut::<EditorDock>() {
                changed |= self.dock.cancel(&mut dock);
            }
            changed |= self.graph.cancel(&session);
            changed |= self.animation.cancel(&session);
            self.notifications
                .report(cx.elapsed(), self.timeline.cancel(&session));
            self.viewport.release(&session);
            self.asset_preview.cancel();
            changed |= self.tree_drag.cancel(&session);
            changed |= self.assets.cancel(&session);
        } else {
            changed |= self.open_native_context(cx, &session);
            if let (Some(frames), Some(snapshot)) = (
                cx.resource::<WindowInputFrames>(),
                cx.resource::<UiPresentationSnapshot>(),
            ) {
                let windows = cx.resource::<Windows>();
                let windows = windows.as_deref();
                self.viewport
                    .keyboard(&frames, windows, &snapshot, &session);
                if let Some(result) = self.asset_preview.input(&frames, windows, &session) {
                    self.notifications.report(cx.elapsed(), result);
                    changed = true;
                }
                if let Some(result) =
                    self.tree_input
                        .keyboard(&frames, window, text_focused, &snapshot, &session)
                {
                    self.notifications.report(cx.elapsed(), result);
                    changed = true;
                }
                if let Some(result) = self.graph.keyboard(&frames, windows, &snapshot, &session) {
                    self.notifications.report(cx.elapsed(), result);
                    changed = true;
                }
            }
        }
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
        // that shows it is asked for ahead.
        let now = cx.elapsed();
        let expiry = [
            self.notifications.next_expiry(now),
            self.graph.next_expiry(now),
        ]
        .into_iter()
        .flatten()
        .reduce(f64::min);
        if let (Some(left), Some(mut commands)) =
            (expiry, cx.resource_mut::<UiPresentationCommands>())
        {
            commands.request_frame_after(std::time::Duration::from_secs_f64(left));
        }
    }
}

impl acacia_script_rs::OnDisable for EditorShell {
    fn on_disable(&mut self, cx: &mut ScriptCtx) {
        if let Some(mut dock) = cx.resource_mut::<EditorDock>() {
            self.dock.cancel(&mut dock);
        }
        self.asset_drag.cancel();
        let canvas = cx.entity();
        if let Some(mut thumbnails) = cx.resource_mut::<EditorThumbnails>() {
            thumbnails.targets.retain(|target| target.canvas != canvas);
        }
        if let Some(mut surfaces) = cx.resource_mut::<EditorSurfaces>() {
            surfaces.targets.retain(|target| target.canvas != canvas);
        }
        if let Some(session) = cx.resource::<SessionHandle>() {
            self.graph.cancel(&session);
            self.animation.cancel(&session);
            self.notifications
                .report(cx.elapsed(), self.timeline.cancel(&session));
            self.assets.cancel(&session);
            self.tree_drag.cancel(&session);
            self.viewport.release(&session);
        }
    }
}
