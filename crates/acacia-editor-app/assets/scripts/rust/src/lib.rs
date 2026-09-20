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
pub mod authoring;
use authoring::EditorAuthoring;
mod activity;
mod asset_browser;
mod asset_preview;
mod asset_structure;
mod browser;
mod collection_elements;
pub mod dock;
mod elements;
mod hierarchy;
mod inspector;
mod menus;
mod modal;
mod notifications;
pub mod platform;
mod presentation;
pub mod profiler;
mod projects;
mod rename;
mod shell_commands;
pub mod surfaces;
pub mod thumbnails;
mod tree_drag;
mod viewport;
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
    version: u64,
    last_action: u64,
    error: String,
    elements: elements::Elements,
    workflow: EditorWorkflow,
    collections: acacia_ui::script::UiCollectionRows,
    inspector: inspector::Inspector,
    dock: dock::view::DockView,
    activity: activity::Activity,
    profiler: profiler::Profiler,
    notifications: notifications::Notifications,
    menus: menus::Menus,
    menu_text_focused: bool,
    projects: projects::Projects,
    authoring: EditorAuthoring,
    viewport: viewport::Viewport,
    asset_preview: asset_preview::AssetPreview,
    structure_authoring: asset_structure::authoring::Authoring,
    tree_drag: tree_drag::TreeDrag,
    rename: rename::Rename,
    hierarchy: hierarchy::Hierarchy,
    assets: asset_browser::AssetBrowser,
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
        let dock_frame = cx.resource_mut::<dock::EditorDock>().and_then(|mut dock| {
            let (window, bounds) = dock_bounds?;
            dock.bounds.insert(window, bounds);
            dock.frames.get(&window).cloned()
        });
        let targets: Vec<_> = cx
            .resource::<UiPresentationSnapshot>()
            .map(|snapshot| {
                SurfaceKind::ALL
                    .into_iter()
                    .filter_map(|(kind, name)| {
                        if !dock_frame.as_ref().is_some_and(|frame| {
                            frame
                                .leaves
                                .iter()
                                .any(|leaf| leaf.selected_panel == kind.panel())
                        }) {
                            return None;
                        }
                        let element = self.elements.get(name)?;
                        let record = snapshot.element(element)?;
                        if !record.visible.get() {
                            return None;
                        }
                        let rect = if matches!(
                            kind,
                            SurfaceKind::AssetPreview | SurfaceKind::AssetOverlay
                        ) {
                            snapshot
                                .element(self.elements.get("asset-preview-input")?)
                                .filter(|element| element.visible.get())?
                                .rect
                                .get()?
                        } else {
                            record.rect.get()?
                        };
                        Some(SurfaceTarget {
                            canvas,
                            element,
                            kind,
                            width: rect.width.get(),
                            height: rect.height.get(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        if let Some(mut surfaces) = cx.resource_mut::<EditorSurfaces>() {
            surfaces.targets.retain(|target| target.canvas != canvas);
            surfaces.targets.extend(targets);
        }
        let targets = cx
            .resource::<UiPresentationSnapshot>()
            .map(|snapshot| {
                self.assets.thumbnails(
                    canvas,
                    &snapshot,
                    &self.elements,
                    &session.read().snapshot.project_path,
                )
            })
            .unwrap_or_default();
        if let Some(mut thumbnails) = cx.resource_mut::<thumbnails::EditorThumbnails>() {
            thumbnails.targets.retain(|target| target.canvas != canvas);
            thumbnails.targets.extend(targets);
        }
        let mut changed = cx
            .resource::<UiPresentationSnapshot>()
            .is_some_and(|snapshot| self.activity.observe(&snapshot, &self.elements));
        changed |= cx
            .resource::<UiPresentationSnapshot>()
            .is_some_and(|snapshot| self.asset_preview.observe(&snapshot, &self.elements));
        changed |= cx
            .resource::<UiPresentationSnapshot>()
            .is_some_and(|snapshot| self.assets.observe(&snapshot, &self.elements));
        if let (Some(snapshot), Some(frames)) = (
            cx.resource::<UiPresentationSnapshot>(),
            cx.resource::<WindowInputFrames>(),
        ) {
            changed |= self
                .tree_drag
                .observe(&snapshot, &frames, &self.elements, &session);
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
                self.error = result.err().unwrap_or_default();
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
                self.error = result.err().unwrap_or_default();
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
            if let Some(result) = self.modal_event(event, cx, &session, metrics) {
                self.viewport.release(&session);
                self.asset_preview.cancel();
                self.tree_drag.cancel(&session);
                self.error = result.err().unwrap_or_default();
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
                self.error = result.err().unwrap_or_default();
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
                    self.error = result.err().unwrap_or_default();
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
                self.error = result.err().unwrap_or_default();
                changed = true;
                continue;
            }
            if let Some(result) = cx
                .resource_mut::<EditorPlatform>()
                .and_then(|mut platform| self.profiler.handle(event, &session, &mut platform))
            {
                self.error = result.err().unwrap_or_default();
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
                self.error = result.err().unwrap_or_default();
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
                self.error = result.err().unwrap_or_default();
                changed = true;
                continue;
            }
            if let Some(result) = self
                .rename
                .handle(event, &session)
                .or_else(|| browser::handle(event, &session))
                .or_else(|| self.assets.handle(event, &session))
                .or_else(|| asset_structure::handle(event, &session))
                .or_else(|| self.asset_preview.handle(event, &session))
            {
                self.error = result.err().unwrap_or_default();
                changed = true;
                continue;
            }
            if let Some(result) = self.activity.handle(event, &session) {
                self.error = result.err().unwrap_or_default();
                changed = true;
                continue;
            }
            if let Some(result) = self.inspector.handle(event, &session) {
                self.error = result.err().unwrap_or_default();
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
            self.viewport.release(&session);
            self.asset_preview.cancel();
            changed |= self.tree_drag.cancel(&session);
        } else if let (Some(frames), Some(snapshot)) = (
            cx.resource::<WindowInputFrames>(),
            cx.resource::<UiPresentationSnapshot>(),
        ) {
            self.viewport.keyboard(&frames, &snapshot, &session);
        }
        let document = cx
            .resource::<UiPresentationSnapshot>()
            .and_then(|snapshot| {
                snapshot
                    .documents()
                    .iter()
                    .find(|document| document.canvas == canvas)
                    .map(|document| (document.document_instance, document.generation))
            });
        let Some((document, generation)) = document else {
            return;
        };
        let workflow = cx
            .resource::<EditorWorkflow>()
            .map(|workflow| workflow.clone())
            .unwrap_or_default();
        let profiler = cx
            .resource::<EditorProfiler>()
            .map(|profiler| profiler.clone())
            .unwrap_or_default();
        if self.document == Some((document, generation))
            && self.version == session.version()
            && !changed
            && found.is_empty()
            && self.workflow == workflow
            && self.dock.matches(dock_frame.as_ref())
            && self.profiler.current(&profiler)
        {
            return;
        }
        let snapshot = session.read();
        let mut menu_model = menus::model::build(
            &snapshot.snapshot,
            &workflow,
            dock_frame.as_ref(),
            &self.authoring,
        );
        let native_menus = cx
            .resource::<acacia_window::WindowMenus>()
            .is_some_and(|menus| menus.native());
        if native_menus {
            menu_model.insert(0, menus::model::application_menu());
        }
        if cx
            .resource::<EditorPlatform>()
            .is_some_and(|platform| platform.dialog_open || platform.new_project.open)
            || self.inspector.picker_open()
            || workflow.rebuild.is_some()
        {
            for menu in &mut menu_model {
                menu.enabled = false;
            }
        }
        if let (Some(window), Some(mut menus)) =
            (window, cx.resource_mut::<acacia_window::WindowMenus>())
        {
            menus.set(window, menu_model.clone());
        }
        let viewport_view = cx
            .resource::<EditorSurfaces>()
            .map(|surfaces| surfaces.viewport_view)
            .unwrap_or_default();
        let Some(mut commands) = cx.resource_mut::<UiPresentationCommands>() else {
            return;
        };
        if self.document != Some((document, generation)) {
            self.collections.clear();
            self.menus = menus::Menus::default();
            self.rename = rename::Rename::default();
        }
        if let Some(window) = window {
            self.projects
                .publish(&mut commands, document, window.0, &mut self.collections);
        }
        self.elements.mount(document, generation, &mut commands);
        for element in found {
            commands.declare_access(element);
        }
        presentation::publish(&mut commands, document, &snapshot.snapshot, &self.error);
        viewport::toolbar::publish(&mut commands, document, &snapshot.snapshot, viewport_view);
        self.menus.publish(
            &mut commands,
            document,
            &menu_model,
            native_menus,
            text_focused,
            &mut self.collections,
        );
        self.notifications
            .publish(&mut commands, document, &mut self.collections);
        browser::publish(
            &mut commands,
            document,
            &snapshot.snapshot,
            &self.elements,
            &mut self.collections,
        );
        asset_structure::publish(
            &mut commands,
            document,
            &snapshot.snapshot,
            &self.elements,
            &mut self.collections,
        );
        self.assets.publish(
            &mut commands,
            document,
            generation,
            &snapshot.snapshot,
            &self.elements,
            &mut self.collections,
        );
        self.structure_authoring
            .publish(&mut commands, document, &snapshot.snapshot);
        self.rename
            .publish(&mut commands, &snapshot.snapshot, &self.elements);
        self.hierarchy.publish(
            &mut commands,
            document,
            &snapshot.snapshot,
            &self.authoring,
            &mut self.collections,
        );
        self.tree_drag
            .publish(&mut commands, document, &self.elements);
        self.asset_preview
            .publish(&mut commands, document, &snapshot.snapshot, &self.elements);
        self.inspector.publish(
            &mut commands,
            document,
            &snapshot.snapshot,
            &mut self.collections,
            &self.elements,
        );
        presentation::publish_workflow(&mut commands, document, &workflow);
        self.activity.publish(
            &mut commands,
            document,
            &snapshot.snapshot,
            &mut self.collections,
            &self.elements,
        );
        self.profiler.publish(
            &mut commands,
            document,
            generation,
            &profiler,
            &snapshot.snapshot.presentation.profiler,
            &self.elements,
            &mut self.collections,
        );
        if let Some(frame) = &dock_frame {
            self.dock.publish(
                &mut commands,
                document,
                generation,
                frame,
                &self.elements,
                &mut self.collections,
            );
        }
        self.workflow = workflow;
        self.document = Some((document, generation));
        self.version = snapshot.version;
    }
}

impl acacia_script_rs::OnDisable for EditorShell {
    fn on_disable(&mut self, cx: &mut ScriptCtx) {
        let canvas = cx.entity();
        if let Some(mut thumbnails) = cx.resource_mut::<EditorThumbnails>() {
            thumbnails.targets.retain(|target| target.canvas != canvas);
        }
        if let Some(mut surfaces) = cx.resource_mut::<EditorSurfaces>() {
            surfaces.targets.retain(|target| target.canvas != canvas);
        }
        if let Some(session) = cx.resource::<SessionHandle>() {
            self.tree_drag.cancel(&session);
            self.viewport.release(&session);
        }
    }
}
