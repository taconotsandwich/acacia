use acacia_editor_host::session_thread::SessionHandle;
use acacia_script_rs::{script, ScriptCtx, Update};
use acacia_ui::script::{UiActionEvent, UiPresentationCommands, UiPresentationSnapshot};
use acacia_ui_api::{UiActionPayloadData, UiDocumentInstanceId};
use surfaces::{EditorSurfaces, SurfaceKind, SurfaceTarget};
use workflow::EditorWorkflow;

mod actions;
mod browser;
mod collections;
mod elements;
mod inspector;
mod presentation;
pub mod surfaces;
pub mod workflow;

#[script(access(
    resource_read(SessionHandle, UiPresentationSnapshot),
    resource_write(UiPresentationCommands, EditorSurfaces, EditorWorkflow),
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
    collections: collections::Collections,
    inspector: inspector::Inspector,
}

impl Update for EditorShell {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let Some(session) = cx.resource::<SessionHandle>().map(|handle| handle.clone()) else {
            return;
        };
        let canvas = cx.entity();
        let found = cx
            .resource::<UiPresentationSnapshot>()
            .map(|snapshot| self.elements.poll(&snapshot))
            .unwrap_or_default();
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
        let mut changed = false;
        let metrics = cx
            .resource::<EditorSurfaces>()
            .map(|surfaces| surfaces.metrics);
        let events: Vec<_> = cx.events::<UiActionEvent>().iter().cloned().collect();
        for event in &events {
            if event.canvas != canvas || event.sequence() <= self.last_action {
                continue;
            }
            self.last_action = event.sequence();
            if let Some(result) = browser::handle(event, &session) {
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
        if self.document == Some((document, generation))
            && self.version == session.version()
            && !changed
            && found.is_empty()
            && self.workflow == workflow
        {
            return;
        }
        let snapshot = session.read();
        let Some(mut commands) = cx.resource_mut::<UiPresentationCommands>() else {
            return;
        };
        if self.document != Some((document, generation)) || !found.is_empty() {
            self.collections.clear();
        }
        self.elements.mount(document, generation, &mut commands);
        for element in found {
            commands.declare_access(element);
        }
        presentation::publish(&mut commands, document, &snapshot.snapshot, &self.error);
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
        self.workflow = workflow;
        self.document = Some((document, generation));
        self.version = snapshot.version;
    }
}
