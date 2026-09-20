use acacia_editor_host::session_thread::SessionHandle;
use acacia_script_rs::{script, ScriptCtx, Update};
use acacia_ui::script::{UiActionEvent, UiPresentationCommands, UiPresentationSnapshot};
use acacia_ui_api::{UiActionPayloadData, UiDocumentInstanceId};
use surfaces::{EditorSurfaces, SurfaceKind, SurfaceTarget};

mod actions;
mod elements;
mod presentation;
pub mod surfaces;

#[script(access(
    resource_read(SessionHandle, UiPresentationSnapshot),
    resource_write(UiPresentationCommands, EditorSurfaces),
    event_read(UiActionEvent)
))]
#[derive(Default, Clone)]
pub struct EditorShell {
    document: Option<UiDocumentInstanceId>,
    version: u64,
    last_action: u64,
    error: String,
    elements: elements::Elements,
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
        for event in &cx.events::<UiActionEvent>() {
            if event.canvas != canvas || event.sequence() <= self.last_action {
                continue;
            }
            self.last_action = event.sequence();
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
                    .map(|document| document.document_instance)
            });
        let Some(document) = document else { return };
        if self.document == Some(document)
            && self.version == session.version()
            && !changed
            && found.is_empty()
        {
            return;
        }
        let snapshot = session.read();
        let Some(mut commands) = cx.resource_mut::<UiPresentationCommands>() else {
            return;
        };
        self.elements.mount(document, &mut commands);
        for element in found {
            commands.declare_access(element);
        }
        presentation::publish(&mut commands, document, &snapshot.snapshot, &self.error);
        self.document = Some(document);
        self.version = snapshot.version;
    }
}
