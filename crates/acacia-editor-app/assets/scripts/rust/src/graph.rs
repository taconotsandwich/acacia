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
mod sliders;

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
    sliders: sliders::Sliders,
    menus: menus::Menus,
    edit_target: Option<acacia_core::AssetId>,
    clipboard: bool,
    compatible_ports: Vec<String>,
}

impl Graph {
    pub(crate) fn native_menu(&self, popup: &str) -> Option<acacia_window::WindowMenu> {
        if self.menus.current != Some(popup) {
            return None;
        }
        match popup {
            "graph-context" => Some(self.menus.context_menu(self.clipboard)),
            "graph-enum-popup" => Some(acacia_window::WindowMenu::new(
                popup,
                "Value",
                self.menus
                    .view
                    .enum_options
                    .iter()
                    .enumerate()
                    .map(|(index, option)| {
                        let mut item =
                            acacia_window::WindowMenuItem::new(&option.value, &option.label, true);
                        item.checked = Some(index == self.menus.view.enum_highlight);
                        acacia_window::WindowMenuEntry::Item(item)
                    })
                    .collect(),
            )),
            _ => None,
        }
    }

    pub(crate) fn native_menu_position(&self) -> [f64; 2] {
        [
            (self.bounds[0] + self.menus.point[0]) as f64,
            (self.bounds[1] + self.menus.point[1]) as f64,
        ]
    }

    pub(crate) fn native_menu_action(
        &mut self,
        popup: &str,
        command: &str,
        session: &SessionHandle,
    ) -> Result<(), String> {
        if self.menus.current != Some(popup) {
            return Err("The graph menu changed; the action was discarded.".into());
        }
        if popup == "graph-enum-popup" {
            self.menus.choose(session, Some(command.into()))
        } else {
            self.menus
                .choose_context(command, session, self.bounds)
                .unwrap_or_else(|| Err("Unknown graph menu command.".into()))
        }
    }

    pub(crate) fn cancel_native_menu(&mut self, session: &SessionHandle) {
        self.menus.cancel(session);
    }

    pub fn poll(&mut self, snapshot: &UiPresentationSnapshot) -> Vec<UiElementId> {
        self.items.poll(snapshot)
    }

    /// Seconds from `now` until a rejected port stops flashing.
    pub fn next_expiry(&self, now: f64) -> Option<f64> {
        self.input
            .rejected_port
            .as_ref()
            .map(|(_, until)| (until - now).max(0.0))
    }

    pub fn observe(
        &mut self,
        snapshot: &UiPresentationSnapshot,
        frames: &acacia_window::WindowInputFrames,
        elements: &Elements,
        session: &SessionHandle,
        now: f64,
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
        let cancelled = self.input.observe(snapshot, frames, session, changed, now);
        let edit_cancelled =
            self.editing
                .observe(snapshot, session, bounds[2] <= 0.0 || bounds[3] <= 0.0);
        let slider_cancelled = self.sliders.observe(
            snapshot,
            frames,
            &self.items,
            session,
            bounds[2] <= 0.0 || bounds[3] <= 0.0,
        );
        changed || cancelled || edit_cancelled || slider_cancelled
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
        let wire_source = self
            .input
            .preview
            .wire
            .as_ref()
            .map(|wire| wire.source.clone());
        let Some(frame) = session.graph_frame(owner, node, wire_source) else {
            self.panel = None;
            self.error.clear();
            return;
        };
        self.view = frame.view;
        self.clipboard = frame.clipboard;
        self.compatible_ports = frame.compatible_ports;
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
