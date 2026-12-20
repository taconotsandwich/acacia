use crate::frame::GraphSessionHandle;
use crate::graph_surface::{GraphPanel, GraphView};
use crate::snapshot::GraphSnapshot;
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui_api::UIElementId;
use acacia_ui_script::UIPresentationSnapshot;

use acacia_editor_ui::{
    actions::ShellActionError,
    collection_elements::CollectionElements,
    elements::Elements,
    panels::{ASSET_CREATE_ITEMS, AssetCreateItems, SHELL_PANELS, ShellPanel, ShellPanelProvider},
    reference_field::ReferenceField,
};

mod commands;
mod editing;
mod fields;
mod geometry;
mod input;
mod live;
mod menus;
mod presentation;
mod regions;
mod rows;
mod side;
mod sliders;

#[derive(Clone, Default)]
pub struct Graph {
    document: Option<(acacia_ui_api::UIDocumentInstanceId, u32)>,
    items: CollectionElements,
    panel: Option<GraphPanel>,
    view: GraphView,
    error: String,
    bounds: [f32; 4],
    minimap_size: [f32; 2],
    input: input::Input,
    editing: editing::Editing,
    sliders: sliders::Sliders,
    plane: side::Plane,
    menus: menus::Menus,
    edit_target: Option<acacia_core::AssetId>,
    clipboard: bool,
    compatible_ports: Vec<String>,
    live: live::Live,
}

impl Graph {
    pub(crate) fn native_menu(&self, popup: &str) -> Option<acacia_window::WindowMenu> {
        if self.menus.current != Some(popup) {
            return None;
        }
        let nested = self.panel.as_ref().is_some_and(regions::nested);
        (popup == "graph-context").then(|| self.menus.context_menu(self.clipboard, nested))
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
    ) -> Result<(), ShellActionError> {
        if self.menus.current != Some(popup) {
            return Err(ShellActionError::refused(
                "The graph menu changed; the action was discarded.",
            ));
        }
        self.menus
            .choose_context(command, session, self.bounds)
            .unwrap_or_else(|| Err(ShellActionError::refused("Unknown graph menu command.")))
    }

    pub(crate) fn cancel_native_menu(&mut self, session: &SessionHandle) {
        self.menus.cancel(session);
    }

    pub fn poll(&mut self, snapshot: &UIPresentationSnapshot) -> Vec<UIElementId> {
        self.items.poll(snapshot)
    }

    /// Seconds from `now` until a rejected port stops flashing or remote live
    /// state polls again.
    pub fn next_expiry(&self, now: f64) -> Option<f64> {
        let rejected = self
            .input
            .rejected_port
            .as_ref()
            .map(|(_, until)| (until - now).max(0.0));
        let remote = self.live.next_expiry(now);
        match (rejected, remote) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    pub fn observe(
        &mut self,
        snapshot: &UIPresentationSnapshot,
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
        if let Some(rect) = elements
            .get("graph-minimap")
            .and_then(|element| snapshot.element(element))
            .filter(|element| element.visible.get())
            .and_then(|element| element.rect.get())
            .filter(|rect| rect.width.get() > 0.0 && rect.height.get() > 0.0)
        {
            self.minimap_size = [rect.width.get(), rect.height.get()];
        }
        if bounds[2] <= 0.0 || bounds[3] <= 0.0 {
            self.edit_target = None;
        }
        let cancelled = self.input.observe(snapshot, frames, session, changed, now);
        let edit_cancelled = self
            .editing
            .observe(snapshot, session, bounds[2] <= 0.0 || bounds[3] <= 0.0);
        let slider_cancelled = self.sliders.observe(
            snapshot,
            frames,
            &self.items,
            session,
            bounds[2] <= 0.0 || bounds[3] <= 0.0,
        );
        let plane_changed = self
            .plane
            .observe(snapshot, frames, elements, session, &mut self.input.access);
        changed || cancelled || edit_cancelled || slider_cancelled || plane_changed
    }

    pub fn refresh(&mut self, session: &SessionHandle) {
        let node = self
            .input
            .preview
            .node
            .clone()
            .zip(self.panel.as_ref())
            .map(|((node, position), panel)| crate::frame::GraphNodePreview {
                asset: panel.asset,
                revision: panel.revision,
                node,
                position,
            });
        let owner = self.menus.owner.clone();
        let wire_source = self.input.preview.wire.as_ref().map(|wire| wire.source.clone());
        let capture_live = self.live.take_capture_request();
        let Some(frame) = session.graph_frame(owner, node, wire_source, capture_live) else {
            self.panel = None;
            self.error.clear();
            return;
        };
        self.view = frame.view;
        self.clipboard = frame.clipboard;
        self.compatible_ports = frame.compatible_ports;
        self.menus.view = frame.menus.unwrap_or_default();
        self.live.apply_frame(frame.live);
        match frame.panel {
            Ok(mut panel) => {
                if !capture_live
                    && self.live.is_active()
                    && let Some(open_panel) = panel.as_mut()
                {
                    open_panel.projection.apply_live_state(self.live.state());
                }
                self.panel = panel;
                self.error.clear();
            }
            Err(error) => {
                self.panel = None;
                self.error = error.to_string();
            }
        }
    }
}

#[linkme::distributed_slice(SHELL_PANELS)]
static GRAPH_PANEL: ShellPanelProvider = ShellPanelProvider {
    package: "acacia-graph",
    create: || Box::new(Graph::default()),
};

#[linkme::distributed_slice(ASSET_CREATE_ITEMS)]
static GRAPH_ASSETS: AssetCreateItems = AssetCreateItems {
    package: "acacia-graph",
    items: |snapshot| {
        snapshot
            .graph_panel()
            .graph_templates
            .iter()
            .map(|template| {
                (
                    format!("asset:graph:{}", template.key),
                    format!("New {}", template.label),
                )
            })
            .collect()
    },
};

const CONTEXT: &str = "graph-context";

impl ShellPanel for Graph {
    fn clone_panel(&self) -> Box<dyn ShellPanel> {
        Box::new(self.clone())
    }

    fn dock_panel(&self) -> &'static str {
        "graph"
    }

    fn poll(&mut self, snapshot: &UIPresentationSnapshot) -> Vec<UIElementId> {
        Graph::poll(self, snapshot)
    }

    fn observe(
        &mut self,
        snapshot: &UIPresentationSnapshot,
        frames: &acacia_window::WindowInputFrames,
        elements: &Elements,
        visible: bool,
        session: &SessionHandle,
        now: f64,
    ) -> Option<Result<(), ShellActionError>> {
        let observed = Graph::observe(self, snapshot, frames, elements, session, now);
        let live_changed = self.live.observe(visible, session, now);
        (observed || live_changed).then_some(Ok(()))
    }

    fn observe_event(&mut self, event: &acacia_ui_script::UIActionEvent) -> bool {
        Graph::observe_event(self, event)
    }

    fn cancel(&mut self, session: &SessionHandle) -> Result<bool, ShellActionError> {
        let live_cancelled = self.live.cancel();
        Ok(Graph::cancel(self, session) || live_cancelled)
    }

    fn reference_field(
        &self,
        event: &acacia_ui_script::UIActionEvent,
        _session: &SessionHandle,
    ) -> Option<(ReferenceField, UIElementId)> {
        Graph::reference_field(self, event)
    }

    fn handle_early(
        &mut self,
        event: &acacia_ui_script::UIActionEvent,
        owner: Option<&acacia_editor::dock::controller::DockWindow>,
        snapshot: &UIPresentationSnapshot,
        elements: &Elements,
        session: &SessionHandle,
        now: f64,
    ) -> Option<Result<(), ShellActionError>> {
        if let Some(result) = self.live.handle(event, session) {
            return Some(result);
        }
        Graph::handle(self, event, owner, snapshot, elements, session, now)
    }

    fn keyboard(
        &mut self,
        frames: &acacia_window::WindowInputFrames,
        windows: Option<&acacia_window::Windows>,
        snapshot: &UIPresentationSnapshot,
        session: &SessionHandle,
    ) -> Option<Result<(), ShellActionError>> {
        Graph::keyboard(self, frames, windows, snapshot, session)
    }

    fn command(
        &mut self,
        action: acacia_ui_api::UIActionId,
        session: &SessionHandle,
    ) -> Option<Result<(), ShellActionError>> {
        Graph::command(self, action, session)
    }

    fn next_expiry(&self, now: f64, _session: &SessionHandle) -> Option<f64> {
        Graph::next_expiry(self, now)
    }

    fn refresh(&mut self, session: &SessionHandle) {
        Graph::refresh(self, session);
    }

    fn configure_menu(&self, menus: &mut [acacia_window::WindowMenu], session: &SessionHandle) {
        Graph::configure_menu(self, menus, session);
    }

    fn context_popups(&self) -> &'static [&'static str] {
        &[CONTEXT]
    }

    fn context_menu(&self, popup: &str) -> Option<acacia_window::WindowMenu> {
        self.native_menu(popup)
    }

    fn context_menu_position(&self, popup: &str) -> Option<[f64; 2]> {
        (popup == CONTEXT).then(|| self.native_menu_position())
    }

    fn choose_context(
        &mut self,
        popup: &str,
        command: &str,
        session: &SessionHandle,
    ) -> Option<Result<(), ShellActionError>> {
        (popup == CONTEXT).then(|| self.native_menu_action(popup, command, session))
    }

    fn cancel_context(&mut self, popup: &str, session: &SessionHandle) {
        if popup == CONTEXT {
            self.cancel_native_menu(session);
        }
    }

    fn publish(
        &mut self,
        commands: &mut acacia_ui_script::UIPresentationCommands,
        document: acacia_ui_api::UIDocumentInstanceId,
        generation: u32,
        snapshot: &acacia_editor::state::EditorPanelSnapshot,
        elements: &Elements,
        collections: &mut acacia_ui_script::UICollectionRows,
    ) {
        Graph::publish(
            self,
            commands,
            document,
            generation,
            &snapshot.assets,
            elements,
            collections,
        );
    }
}
