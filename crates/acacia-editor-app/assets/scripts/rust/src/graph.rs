use acacia_editor_host::{
    graph_surface::{GraphPanel, GraphView},
    session_thread::SessionHandle,
};
use acacia_ui::script::UiPresentationSnapshot;
use acacia_ui_api::UiElementId;

use crate::{collection_elements::CollectionElements, elements::Elements};

mod geometry;
mod input;
mod presentation;
mod rows;

#[derive(Clone, Default)]
pub struct Graph {
    document: Option<(acacia_ui_api::UiDocumentInstanceId, u32)>,
    items: CollectionElements,
    panel: Option<GraphPanel>,
    view: GraphView,
    error: String,
    bounds: [f32; 4],
    input: input::Input,
}

impl Graph {
    pub fn poll(&mut self, snapshot: &UiPresentationSnapshot) -> Vec<UiElementId> {
        self.items.poll(snapshot)
    }

    pub fn observe(
        &mut self,
        snapshot: &UiPresentationSnapshot,
        frames: &acacia_window::WindowInputFrames,
        elements: &Elements,
        session: &SessionHandle,
    ) -> bool {
        let bounds = elements
            .get("graph-canvas")
            .and_then(|element| snapshot.element(element))
            .filter(|element| element.visible.get())
            .and_then(|element| element.rect.get())
            .map(|rect| [rect.x, rect.y, rect.width.get(), rect.height.get()])
            .unwrap_or_default();
        let changed = self.bounds != bounds;
        self.bounds = bounds;
        let cancelled = self.input.observe(snapshot, frames, session, changed);
        changed || cancelled
    }

    pub fn refresh(&mut self, session: &SessionHandle) {
        let Some((result, view)) = session.with_services(|services| {
            let surface = services.graph_surface();
            let panel = surface.project_session(&mut services.session().borrow_mut());
            (panel, surface.view())
        }) else {
            self.panel = None;
            self.error.clear();
            return;
        };
        self.view = view;
        match result {
            Ok(panel) => {
                self.panel = panel;
                self.error.clear();
            }
            Err(error) => {
                self.panel = None;
                self.error = error;
            }
        }
    }
}
