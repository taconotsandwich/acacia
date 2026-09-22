use acacia_editor_host::{
    graph_surface::{GraphPanel, GraphView},
    session_thread::SessionHandle,
};
use acacia_ui::script::UiPresentationSnapshot;
use acacia_ui_api::UiElementId;

use crate::{collection_elements::CollectionElements, elements::Elements};

mod commands;
mod editing;
mod geometry;
mod input;
mod menus;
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
    editing: editing::Editing,
    menus: menus::Menus,
    edit_target: Option<acacia_core::AssetId>,
    clipboard: bool,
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
        if bounds[2] <= 0.0 || bounds[3] <= 0.0 {
            self.edit_target = None;
        }
        let cancelled = self.input.observe(snapshot, frames, session, changed);
        let edit_cancelled =
            self.editing
                .observe(snapshot, session, bounds[2] <= 0.0 || bounds[3] <= 0.0);
        changed || cancelled || edit_cancelled
    }

    pub fn refresh(&mut self, session: &SessionHandle) {
        let node = self
            .input
            .preview
            .node
            .clone()
            .zip(self.panel.as_ref())
            .map(|((node, position), panel)| {
                acacia_editor_host::session_thread::GraphNodePreview {
                    asset: panel.asset,
                    revision: panel.revision,
                    node,
                    position,
                }
            });
        let owner = self.menus.owner.clone();
        let Some(frame) = session.graph_frame(owner, node) else {
            self.panel = None;
            self.error.clear();
            return;
        };
        self.view = frame.view;
        self.clipboard = frame.clipboard;
        self.menus.view = frame.menus.unwrap_or_default();
        match frame.panel {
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
