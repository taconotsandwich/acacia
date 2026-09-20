use acacia_editor_host::session_thread::SessionHandle;
use acacia_script_rs::{script, ScriptCtx, Update};
use acacia_ui::script::{UiActionEvent, UiPresentationCommands, UiPresentationSnapshot};
use acacia_ui_api::{UiActionPayloadData, UiDocumentInstanceId};
use dock::EditorDock;
use platform::EditorPlatform;
use profiler::EditorProfiler;
use surfaces::{EditorSurfaces, SurfaceKind, SurfaceTarget};
use workflow::EditorWorkflow;

mod actions;
mod activity;
mod browser;
mod collection_elements;
pub mod dock;
mod elements;
mod inspector;
mod notifications;
pub mod platform;
mod presentation;
pub mod profiler;
pub mod surfaces;
pub mod workflow;

#[script(access(
    resource_read(SessionHandle, UiPresentationSnapshot, EditorProfiler),
    resource_write(
        UiPresentationCommands,
        EditorSurfaces,
        EditorWorkflow,
        EditorDock,
        EditorPlatform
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
                        let element = self.elements.get(name)?;
                        let rect = snapshot.element(element)?.rect.get()?;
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
        let mut changed = cx
            .resource::<UiPresentationSnapshot>()
            .is_some_and(|snapshot| self.activity.observe(&snapshot, &self.elements));
        let incoming = if dock_bounds.is_some_and(|(window, _)| window == 0) {
            cx.resource_mut::<EditorPlatform>()
                .map(|mut platform| std::mem::take(&mut platform.notifications))
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        changed |= self.notifications.update(cx.elapsed(), incoming);
        let metrics = cx
            .resource::<EditorSurfaces>()
            .map(|surfaces| surfaces.metrics);
        let events: Vec<_> = cx.events::<UiActionEvent>().iter().cloned().collect();
        self.dock.begin_frame();
        for event in &events {
            if event.canvas != canvas || event.sequence() <= self.last_action {
                continue;
            }
            self.last_action = event.sequence();
            if self.notifications.handle(event) {
                changed = true;
                continue;
            }
            if let Some(UiActionPayloadData::Command(command)) = event.payload() {
                if cx
                    .resource_mut::<EditorPlatform>()
                    .is_some_and(|mut platform| platform.command(command.action))
                {
                    changed = true;
                    continue;
                }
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
            if let Some(result) = browser::handle(event, &session) {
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
            if let (Some(UiActionPayloadData::Command(command)), Some(metrics)) =
                (event.payload(), metrics)
            {
                if let Some(result) = cx
                    .resource_mut::<EditorWorkflow>()
                    .and_then(|mut workflow| workflow.dispatch(command.action, &session, metrics))
                {
                    self.error = result.err().unwrap_or_default();
                    changed = true;
                    continue;
                }
            }
            let request = match event.payload() {
                Some(UiActionPayloadData::Command(command)) => actions::request(command.action),
                Some(UiActionPayloadData::Selection(selection))
                    if Some(event.source()) == self.elements.get("hierarchy") =>
                {
                    Some(actions::select_nodes(event, selection))
                }
                _ => None,
            };
            if let Some(request) = request {
                let response = session.dispatch(request);
                self.error = if response.is_success() {
                    String::new()
                } else {
                    response.message
                };
                changed = true;
            }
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
        let Some(mut commands) = cx.resource_mut::<UiPresentationCommands>() else {
            return;
        };
        if self.document != Some((document, generation)) {
            self.collections.clear();
        }
        self.elements.mount(document, generation, &mut commands);
        for element in found {
            commands.declare_access(element);
        }
        presentation::publish(&mut commands, document, &snapshot.snapshot, &self.error);
        self.notifications
            .publish(&mut commands, document, &mut self.collections);
        browser::publish(
            &mut commands,
            document,
            &snapshot.snapshot,
            &self.elements,
            &mut self.collections,
        );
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
