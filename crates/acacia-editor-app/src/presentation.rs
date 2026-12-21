use acacia_core::Entity;
use acacia_editor_host::{
    presentation::{PresentationEndpoint, PresentationPayload, PresentationProvider, PresentationUIEvent},
    session_thread::{EditorOverlayCanvases, EditorSettingsPageCanvas, EditorWindowCanvases, SessionHandle},
};
use acacia_ui_script::{UIPresentationForward, UIPresentationForwarder, UIPresentationProxy};
use std::{any::Any, rc::Rc};

#[derive(Default)]
struct EditorPresentation(UIPresentationProxy);

const PRESENTATION: PresentationProvider = PresentationProvider {
    create: || Rc::new(EditorPresentation::default()),
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(PRESENTATION);
}

impl PresentationEndpoint for EditorPresentation {
    fn bind(&self) -> Box<dyn Any> {
        Box::new(self.0.bind())
    }

    fn receive(&self, payload: PresentationPayload) {
        self.0.receive(
            *payload
                .downcast::<UIPresentationForward>()
                .expect("the editor frontend sends UI presentation deliveries"),
        );
    }

    fn take(&self) -> Vec<Vec<u8>> {
        self.0.take_recorded()
    }

    fn presents(&self, canvas: Entity) -> bool {
        self.0.presents(canvas)
    }

    fn execute(&self, message: &[u8]) -> Result<Vec<u8>, acacia_editor_host::presentation::PresentationError> {
        self.0
            .execute(message)
            .map_err(acacia_editor_host::presentation::PresentationError::endpoint)
    }

    fn take_events(&self, canvas: Entity) -> Vec<PresentationUIEvent> {
        self.0
            .take_event_wire(canvas)
            .into_iter()
            .map(|event| PresentationUIEvent {
                frame: event.frame,
                sequence: event.sequence,
                wire: event.wire,
            })
            .collect()
    }
}

pub(crate) fn install(app: &mut acacia_app::App) {
    app.add_resource(UIPresentationForwarder::default());
    app.add_exclusive_system(acacia_ecs::Phase::Update, forward_presentation);
}

pub fn forward_presentation(world: &mut acacia_ecs::World) {
    let forward = {
        let world = &*world;
        match world.resources().borrow_mut::<UIPresentationForwarder>() {
            Some(mut forwarder) => forwarder.forward(world),
            None => return,
        }
    };
    let canvases = world
        .get_resource::<EditorWindowCanvases>()
        .map(|canvases| canvases.0.clone())
        .unwrap_or_default();
    let overlays = world
        .get_resource::<EditorOverlayCanvases>()
        .map(|canvases| canvases.0.clone())
        .unwrap_or_default();
    let settings_page = world
        .get_resource::<EditorSettingsPageCanvas>()
        .and_then(|canvas| canvas.0);
    if forward.is_none() && canvases.is_empty() && overlays.is_empty() && settings_page.is_none() {
        return;
    }
    let Some(session) = world.get_resource::<SessionHandle>().as_deref().cloned() else {
        return;
    };
    // Input moving the action stream on, or the presented canvases changing,
    // reaches the session's proxy every frame. Only an action or an editor
    // surface runs a handler there, whose writes this frame has to wait for.
    let raises_nothing = canvases.is_empty()
        && overlays.is_empty()
        && settings_page.is_none()
        && forward.as_ref().is_none_or(|forward| forward.events().is_empty());
    match forward {
        Some(forward) if raises_nothing => session.pass_on_presentation(Box::new(forward)),
        forward => {
            if let Some(messages) = session.present(
                forward.map(|forward| Box::new(forward) as PresentationPayload),
                canvases,
                overlays,
                settings_page,
            ) {
                acacia_ui_script::apply_presentation_messages(world, &messages);
            }
        }
    }
}

#[cfg(test)]
#[path = "tests/session_presentation.rs"]
mod tests;
