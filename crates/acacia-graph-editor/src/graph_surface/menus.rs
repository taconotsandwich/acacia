use super::GraphSurfaceState;
use crate::graph_authoring::{GraphEditorSnapshot, GraphEnumOption, GraphNodeCreateOption};
use crate::graph_projection::list_element;
use crate::session::GraphEditing;
use acacia_core::AssetId;
use acacia_editor::dock::controller::DockWindow;
use acacia_editor::session::{
    EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession,
};
use acacia_graph::NodeId;
use std::path::PathBuf;

#[derive(Clone, PartialEq, Eq)]
struct Identity {
    asset: AssetId,
    revision: u64,
    source: PathBuf,
    region: Vec<NodeId>,
}
impl Identity {
    fn capture(snapshot: &GraphEditorSnapshot) -> Self {
        Self {
            asset: snapshot.asset_id,
            revision: snapshot.revision,
            source: snapshot.source_path.clone(),
            region: snapshot.view.region.clone(),
        }
    }
    fn matches(&self, session: &EditorSession) -> bool {
        session
            .graphs()
            .graph_snapshot()
            .is_some_and(|snapshot| *self == Self::capture(&snapshot))
    }
}
struct ContextCapture {
    identity: Identity,
    kind: String,
    id: String,
}

#[derive(Clone, Copy)]
pub enum ContextAction {
    Copy,
    Duplicate,
    Delete,
    Disconnect,
    MoveOut,
}

struct CreateCapture {
    identity: Identity,
    authored: [f32; 2],
    anchor: [f32; 2],
}
struct EnumCapture {
    identity: Identity,
    owner: String,
    property: String,
    anchor: [f32; 2],
    options: Vec<GraphEnumOption>,
}

#[derive(Default)]
pub(super) struct GraphMenus {
    context: Option<ContextCapture>,
    create: Option<CreateCapture>,
    filter: String,
    highlight: usize,
    enumeration: Option<EnumCapture>,
    enum_highlight: usize,
}

#[derive(Clone, Default)]
pub struct GraphMenuView {
    pub create_open: bool,
    pub create_anchor: [f32; 2],
    pub filter: String,
    pub highlight: usize,
    pub rows: Vec<GraphNodeCreateOption>,
    pub enum_open: bool,
    pub enum_anchor: [f32; 2],
    pub enum_highlight: usize,
    pub enum_options: Vec<GraphEnumOption>,
}

impl GraphSurfaceState {
    fn with_menus<T>(&self, window: &DockWindow, apply: impl FnOnce(&mut GraphMenus) -> T) -> T {
        let mut windows = self.menus.borrow_mut();
        let index = windows
            .iter()
            .position(|(owner, _)| owner == window)
            .unwrap_or_else(|| {
                windows.push((window.clone(), GraphMenus::default()));
                windows.len() - 1
            });
        apply(&mut windows[index].1)
    }

    pub fn open_context(
        &self,
        session: &mut EditorSession,
        window: &DockWindow,
        point: [f32; 2],
    ) -> (String, Option<EditorCommandResult>) {
        let hit = self.hit_at(point);
        let kind = if matches!(hit.kind, "node" | "edge" | "port") {
            hit.kind
        } else {
            ""
        };
        let result = (!kind.is_empty()).then(|| {
            session
                .graphs_mut()
                .select_graph_element_by_id(kind, &hit.id, false)
        });
        self.with_menus(window, |menu| {
            menu.context = session
                .graphs()
                .graph_snapshot()
                .filter(|_| !kind.is_empty())
                .map(|snapshot| ContextCapture {
                    identity: Identity::capture(&snapshot),
                    kind: kind.into(),
                    id: hit.id,
                });
        });
        (kind.into(), result)
    }

    pub fn context_command(
        &self,
        session: &mut EditorSession,
        window: &DockWindow,
        action: ContextAction,
    ) -> EditorCommandResult {
        let capture = self.with_menus(window, |menu| menu.context.take());
        let Some(capture) = capture.filter(|capture| capture.identity.matches(session)) else {
            return stale_menu();
        };
        let selected =
            session
                .graphs_mut()
                .select_graph_element_by_id(&capture.kind, &capture.id, false);
        if selected.error_kind.is_some() {
            return selected;
        }
        match action {
            ContextAction::Copy => session.graphs_mut().copy_graph_selection(),
            ContextAction::Duplicate => self.duplicate(session),
            ContextAction::Delete => session.graphs_mut().delete_selected_graph_elements().0,
            ContextAction::Disconnect if capture.kind == "node" => {
                session
                    .graphs_mut()
                    .disconnect_graph_node_edges(&capture.id)
                    .0
            }
            ContextAction::Disconnect if capture.kind == "port" => {
                session
                    .graphs_mut()
                    .disconnect_graph_port_edges(&capture.id)
                    .0
            }
            ContextAction::MoveOut if capture.kind == "node" => {
                session.graphs_mut().move_graph_node_out(&capture.id).0
            }
            _ => stale_menu(),
        }
    }

    pub fn menu_view(&self, window: &DockWindow) -> GraphMenuView {
        self.with_menus(window, |menu| GraphMenuView {
            create_open: menu.create.is_some(),
            create_anchor: menu
                .create
                .as_ref()
                .map_or([0.0; 2], |capture| capture.anchor),
            filter: menu.filter.clone(),
            highlight: menu.highlight,
            rows: self.ranked_create_options(&menu.filter),
            enum_open: menu.enumeration.is_some(),
            enum_anchor: menu
                .enumeration
                .as_ref()
                .map_or([0.0; 2], |capture| capture.anchor),
            enum_highlight: menu.enum_highlight,
            enum_options: menu
                .enumeration
                .as_ref()
                .map_or_else(Vec::new, |capture| capture.options.clone()),
        })
    }

    pub fn reconcile_menus(&self, session: &EditorSession) {
        for (_, menu) in &mut *self.menus.borrow_mut() {
            if menu
                .create
                .as_ref()
                .is_some_and(|capture| !capture.identity.matches(session))
            {
                menu.create = None;
            }
            if menu
                .enumeration
                .as_ref()
                .is_some_and(|capture| !capture.identity.matches(session))
            {
                menu.enumeration = None;
            }
        }
    }

    pub fn close_window_menus(&self, window: &DockWindow) {
        self.menus.borrow_mut().retain(|(owner, _)| owner != window);
    }
    pub fn close_create(&self, window: &DockWindow) {
        self.with_menus(window, |menu| {
            menu.create = None;
            menu.filter.clear();
            menu.highlight = 0;
        });
    }
    pub fn filter_create(&self, window: &DockWindow, filter: &str) {
        self.with_menus(window, |menu| {
            menu.filter = filter.into();
            menu.highlight = 0;
        });
    }
    pub fn highlight_create(&self, window: &DockWindow, index: i32) {
        self.with_menus(window, |menu| {
            menu.highlight = (index.max(0) as usize).min(
                self.ranked_create_options(&menu.filter)
                    .len()
                    .saturating_sub(1),
            );
        });
    }
    pub fn open_create(&self, session: &EditorSession, window: &DockWindow, point: [f32; 2]) {
        self.with_menus(window, |menu| {
            menu.filter.clear();
            menu.highlight = 0;
            menu.create = session.graphs().graph_snapshot().map(|snapshot| {
                let origin = self.origin();
                let authored = [
                    (point[0] - snapshot.view.pan[0]) / snapshot.view.zoom - origin[0],
                    (point[1] - snapshot.view.pan[1]) / snapshot.view.zoom - origin[1],
                ];
                CreateCapture {
                    identity: Identity::capture(&snapshot),
                    authored,
                    anchor: point,
                }
            });
        });
    }
    pub fn create_from_palette(
        &self,
        session: &mut EditorSession,
        window: &DockWindow,
        explicit_kind: Option<&str>,
    ) -> EditorCommandResult {
        let (capture, kind) = self.with_menus(window, |menu| {
            let rows = self.ranked_create_options(&menu.filter);
            let kind = explicit_kind.map(str::to_owned).unwrap_or_else(|| {
                rows.get(menu.highlight)
                    .map_or_else(|| menu.filter.clone(), |row| row.kind.clone())
            });
            menu.filter.clear();
            menu.highlight = 0;
            (menu.create.take(), kind)
        });
        let Some(capture) = capture.filter(|capture| capture.identity.matches(session)) else {
            return stale_menu();
        };
        session
            .graphs_mut()
            .create_graph_node(&kind, capture.authored[0], capture.authored[1])
            .0
    }

    pub fn open_enum(
        &self,
        session: &EditorSession,
        window: &DockWindow,
        owner: &str,
        property: &str,
        anchor: [f32; 2],
    ) {
        self.with_menus(window, |menu| {
            menu.enum_highlight = 0;
            let options = if let Some((list, index, fields)) = list_element(property) {
                session
                    .graphs()
                    .graph_list_element_options(owner, list, index, &fields)
            } else if session.graphs().graph_has_edge(owner) {
                session
                    .graphs()
                    .graph_edge_property_options(owner, property)
            } else {
                session
                    .graphs()
                    .graph_node_property_options(owner, property)
            };
            menu.enumeration = session
                .graphs()
                .graph_snapshot()
                .filter(|_| !options.is_empty())
                .map(|snapshot| EnumCapture {
                    identity: Identity::capture(&snapshot),
                    owner: owner.into(),
                    property: property.into(),
                    anchor,
                    options,
                });
        });
    }
    pub fn close_enum(&self, window: &DockWindow) {
        self.with_menus(window, |menu| menu.enumeration = None);
    }
    pub fn highlight_enum(&self, window: &DockWindow, index: i32) {
        self.with_menus(window, |menu| {
            menu.enum_highlight = (index.max(0) as usize).min(
                menu.enumeration
                    .as_ref()
                    .map_or(0, |capture| capture.options.len().saturating_sub(1)),
            );
        });
    }
    pub fn choose_enum(
        &self,
        session: &mut EditorSession,
        window: &DockWindow,
        value: Option<&str>,
    ) -> EditorCommandResult {
        let (capture, highlight) = self.with_menus(window, |menu| {
            (menu.enumeration.take(), menu.enum_highlight)
        });
        let Some(capture) = capture.filter(|capture| capture.identity.matches(session)) else {
            return stale_menu();
        };
        let Some(value) = value.or_else(|| {
            capture
                .options
                .get(highlight)
                .map(|option| option.value.as_str())
        }) else {
            return stale_menu();
        };
        if !capture.options.iter().any(|option| option.value == value) {
            return stale_menu();
        }
        super::commands::commit_property(session, &capture.owner, &capture.property, -1, value)
    }
}

fn stale_menu() -> EditorCommandResult {
    EditorCommandResult::failed(
        "The graph changed; the menu edit was discarded.",
        "graph",
        EditorCommandErrorKind::Validation,
        vec![EditorRefreshHint::Inspector],
    )
}
