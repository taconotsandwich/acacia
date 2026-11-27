use crate::graph_surface::GraphSurfaceState;
use crate::graph_surface::{ContextAction, GraphMenuView};
use crate::session::GraphEditing;
use crate::snapshot::GraphSnapshot;
use acacia_editor::dock::controller::DockWindow;
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui::script::{UiActionEvent, UiCollectionRow, UiCollectionRows, UiPresentationCommands};
use acacia_ui_api::{UiDocumentInstanceId, UiEventId, UiEventPhase, UiPropertyId};
use acacia_window::{WindowId, WindowInputFrames};

use super::geometry;
use acacia_editor_ui::{
    elements::Elements,
    presentation::{flag, text},
};

#[derive(Clone, Default)]
pub(super) struct Menus {
    pub owner: Option<DockWindow>,
    pub view: GraphMenuView,
    window: u64,
    pub(super) current: Option<&'static str>,
    shown: Option<&'static str>,
    pub(super) point: [f32; 2],
    context: Option<(acacia_core::AssetId, u64)>,
    kind: String,
    enum_focus: Option<String>,
}

impl Menus {
    pub(super) fn context_menu(&self, clipboard: bool, nested: bool) -> acacia_window::WindowMenu {
        // An empty key is Slint's separator line between the node's copy
        // and its destructive commands.
        let context = match self.kind.as_str() {
            "node" if nested => vec![
                ("copy", "Copy"),
                ("duplicate", "Duplicate"),
                ("move-out", "Move Out of Region"),
                ("", ""),
                ("delete", "Delete"),
                ("disconnect", "Disconnect All"),
            ],
            "node" => vec![
                ("copy", "Copy"),
                ("duplicate", "Duplicate"),
                ("", ""),
                ("delete", "Delete"),
                ("disconnect", "Disconnect All"),
            ],
            "edge" => vec![("delete", "Delete Wire")],
            "port" => vec![("disconnect", "Disconnect")],
            _ => vec![
                ("create", "Create Node"),
                ("frame", "Frame Selection"),
                ("paste", "Paste"),
                ("select-all", "Select All"),
            ],
        };
        acacia_window::WindowMenu::new(
            "graph-context",
            "Graph",
            context
                .into_iter()
                .map(|(key, label)| match key {
                    "" => acacia_window::WindowMenuEntry::Separator,
                    _ => acacia_window::WindowMenuEntry::Item(acacia_window::WindowMenuItem::new(
                        key,
                        label,
                        key != "paste" || clipboard,
                    )),
                })
                .collect(),
        )
    }

    pub fn cancel(&mut self, session: &SessionHandle) -> bool {
        let changed = self.current.take().is_some();
        self.context = None;
        self.enum_focus = None;
        if let Some(owner) = self.owner.clone() {
            session.with_services(move |services| {
                services
                    .domain::<GraphSurfaceState>()
                    .close_window_menus(&owner)
            });
        }
        changed
    }

    pub fn open_create(&mut self, session: &SessionHandle, point: [f32; 2]) {
        let Some(owner) = self.owner.clone() else {
            return;
        };
        self.cancel(session);
        session.with_services(move |services| {
            services.domain::<GraphSurfaceState>().open_create(
                &services.session().borrow(),
                &owner,
                point,
            )
        });
        self.point = point;
        self.current = Some("graph-create-popup");
    }

    pub fn open_context(&mut self, session: &SessionHandle, point: [f32; 2]) {
        let Some(owner) = self.owner.clone() else {
            return;
        };
        self.cancel(session);
        let Some((kind, context)) = session
            .with_services(move |services| {
                let mut session = services.session().borrow_mut();
                let snapshot = session.graphs().graph_snapshot()?;
                let surface = [
                    (point[0] - snapshot.view.pan[0]) / snapshot.view.zoom,
                    (point[1] - snapshot.view.pan[1]) / snapshot.view.zoom,
                ];
                let (kind, _) = services.domain::<GraphSurfaceState>().open_context(
                    &mut session,
                    &owner,
                    surface,
                );
                Some((kind, (snapshot.asset_id, snapshot.revision)))
            })
            .flatten()
        else {
            return;
        };
        self.context = Some(context);
        self.kind = kind;
        self.point = point;
        self.current = Some("graph-context");
    }

    pub fn handle(
        &mut self,
        event: &UiActionEvent,
        session: &SessionHandle,
        bounds: [f32; 4],
    ) -> Option<Result<(), String>> {
        if event.authored_id().starts_with("graph-") {
            self.window = event.window();
        }
        if event.what() == (UiEventId::Popup, UiEventPhase::End)
            && self.current == Some(event.authored_id())
        {
            self.cancel(session);
            return Some(Ok(()));
        }
        let owner = self.owner.clone()?;
        if event.authored_id() == "graph-enum-popup"
            && event.what() == (UiEventId::Popup, UiEventPhase::Start)
        {
            self.enum_focus = self
                .view
                .enum_options
                .get(self.view.enum_highlight)
                .map(|option| option.value.clone());
            return Some(Ok(()));
        }
        // Hover writes the shared highlight, as Slint's rows do, so the
        // pointer and the arrow keys move one cursor. An enum row also takes
        // focus under the pointer, because Return chooses the focused row.
        if matches!(
            event.what(),
            (UiEventId::Focus, UiEventPhase::Start) | (UiEventId::Hover, UiEventPhase::Start)
        ) && event.authored_id() == "graph-enum-option"
        {
            let key = event.item_text_key()?;
            let index = self
                .view
                .enum_options
                .iter()
                .position(|option| option.value == key)?;
            if event.what() == (UiEventId::Hover, UiEventPhase::Start) {
                self.enum_focus = Some(key.to_owned());
            }
            session.with_services(move |services| {
                services
                    .domain::<GraphSurfaceState>()
                    .highlight_enum(&owner, index as i32)
            })?;
            return Some(Ok(()));
        }
        if event.authored_id() == "graph-create-option"
            && event.what() == (UiEventId::Hover, UiEventPhase::Start)
        {
            let index = self
                .view
                .rows
                .iter()
                .position(|row| Some(row.kind.as_str()) == event.item_text_key())?;
            session.with_services(move |services| {
                services
                    .domain::<GraphSurfaceState>()
                    .highlight_create(&owner, index as i32)
            })?;
            return Some(Ok(()));
        }
        if event.authored_id() == "graph-create-filter" {
            if event.changed() == Some(UiPropertyId::TEXT) {
                let filter = event.text()?.to_owned();
                session.with_services(move |services| {
                    services
                        .domain::<GraphSurfaceState>()
                        .filter_create(&owner, &filter)
                })?;
                return Some(Ok(()));
            }
            if event.what() == (UiEventId::Submit, UiEventPhase::End) {
                return Some(self.choose(session, None));
            }
        }
        if event.what() != (UiEventId::Command, UiEventPhase::End) {
            return None;
        }
        match event.authored_id() {
            "graph-create" => {
                self.open_create(session, [bounds[2] / 2.0, bounds[3] / 2.0]);
                Some(Ok(()))
            }
            "graph-delete" => Some(acacia_editor_ui::actions::result(
                session
                    .command(|session| session.graphs_mut().delete_selected_graph_elements().0)?,
            )),
            "graph-create-option" | "graph-enum-option" => {
                Some(self.choose(session, event.item_text_key().map(str::to_owned)))
            }
            "graph-create-exact" if !self.view.filter.is_empty() => {
                Some(self.choose(session, Some(self.view.filter.clone())))
            }
            "graph-property-enum" => {
                let (element, property) = event
                    .item_text_key()?
                    .strip_prefix("property:")?
                    .split_once(':')?;
                let element = element.to_owned();
                let property = property.to_owned();
                self.cancel(session);
                // The field's property position is stable for the captured
                // revision. Slint anchors the popover at the value field's
                // top-left: 86 right of the row and 4 + 22 down it.
                let point = session.with_services(move |services| {
                    let session = services.session().borrow();
                    let snapshot = session.graphs().graph_snapshot()?;
                    let projection =
                        crate::graph_surface::project_graph_snapshot(&snapshot).ok()?;
                    let row = projection
                        .properties
                        .iter()
                        .find(|row| row.owner_id() == element && row.property == property)?;
                    let point = [
                        (row.x + 86.0) * snapshot.view.zoom + snapshot.view.pan[0],
                        (row.y + 26.0) * snapshot.view.zoom + snapshot.view.pan[1],
                    ];
                    services
                        .domain::<GraphSurfaceState>()
                        .open_enum(&session, &owner, &element, &property, point);
                    Some(point)
                })??;
                self.point = point;
                self.current = Some("graph-enum-popup");
                Some(Ok(()))
            }
            _ => None,
        }
    }

    pub(super) fn choose_context(
        &mut self,
        key: &str,
        session: &SessionHandle,
        bounds: [f32; 4],
    ) -> Option<Result<(), String>> {
        let owner = self.owner.clone()?;
        if self.context
            != session
                .read()
                .snapshot
                .graph_panel()
                .graph_editor
                .as_ref()
                .map(|graph| (graph.asset_id, graph.revision))
        {
            self.cancel(session);
            return Some(Err("The graph changed; the menu edit was discarded.".into()));
        }
        if key == "create" {
            self.open_create(session, self.point);
            return Some(Ok(()));
        }
        let context = self.context.take()?;
        let point = self.point;
        let action = match key {
            "copy" => Some(ContextAction::Copy),
            "duplicate" => Some(ContextAction::Duplicate),
            "delete" => Some(ContextAction::Delete),
            "disconnect" => Some(ContextAction::Disconnect),
            "move-out" => Some(ContextAction::MoveOut),
            "paste" | "frame" | "select-all" => None,
            _ => return None,
        };
        self.current = None;
        let key = key.to_owned();
        session.with_services(move |services| {
            let mut session = services.session().borrow_mut();
            let Some(snapshot) = session
                .graphs()
                .graph_snapshot()
                .filter(|graph| (graph.asset_id, graph.revision) == context)
            else {
                return Err("The graph changed; the menu edit was discarded.".into());
            };
            let result = if let Some(action) = action {
                services
                    .domain::<GraphSurfaceState>()
                    .context_command(&mut session, &owner, action)
            } else if key == "frame" {
                services
                    .domain::<GraphSurfaceState>()
                    .frame_selection(&mut session, [bounds[2], bounds[3]])
            } else if key == "select-all" {
                session.graphs_mut().select_graph_elements(
                    services.domain::<GraphSurfaceState>().selectable_elements(),
                    false,
                )
            } else {
                services.domain::<GraphSurfaceState>().paste_at(
                    &mut session,
                    [
                        (point[0] - snapshot.view.pan[0]) / snapshot.view.zoom,
                        (point[1] - snapshot.view.pan[1]) / snapshot.view.zoom,
                    ],
                )
            };
            services
                .render()
                .refresh_editor(&mut session, &result.refresh_hints);
            acacia_editor_ui::actions::result(result)
        })
    }

    pub(super) fn choose(
        &mut self,
        session: &SessionHandle,
        key: Option<String>,
    ) -> Result<(), String> {
        let owner = self.owner.clone().ok_or("The graph window closed")?;
        let current = self.current.take();
        session
            .with_services(move |services| {
                let mut session = services.session().borrow_mut();
                let result =
                    match current {
                        Some("graph-create-popup") => services
                            .domain::<GraphSurfaceState>()
                            .create_from_palette(&mut session, &owner, key.as_deref()),
                        Some("graph-enum-popup") => services
                            .domain::<GraphSurfaceState>()
                            .choose_enum(&mut session, &owner, key.as_deref()),
                        _ => return Ok(()),
                    };
                services
                    .render()
                    .refresh_editor(&mut session, &result.refresh_hints);
                acacia_editor_ui::actions::result(result)
            })
            .unwrap_or_else(|| Err("Graph services are unavailable".into()))
    }

    pub fn keyboard(
        &mut self,
        frames: &WindowInputFrames,
        session: &SessionHandle,
    ) -> Option<Result<(), String>> {
        let current = self.current?;
        // Slint's popovers stay open when their window loses focus: only
        // Escape, a choice or a click outside closes them.
        let frame = frames.get(WindowId(self.window))?;
        let owner = self.owner.clone()?;
        // Each press steps, auto-repeats included, as Slint's popovers take
        // every `KeyPressed` (`create.slint` 70-78).
        let mut took = false;
        for key in frame.key_presses() {
            match key.control_path.as_str() {
                "Keyboard/Escape" => {
                    self.cancel(session);
                    return Some(Ok(()));
                }
                "Keyboard/ArrowDown" | "Keyboard/ArrowUp" if current == "graph-create-popup" => {
                    let delta = if key.control_path == "Keyboard/ArrowDown" {
                        1
                    } else {
                        -1
                    };
                    let index = self.view.highlight as i32 + delta;
                    let owner = owner.clone();
                    if let Some(highlight) = session.with_services(move |services| {
                        let surface = services.domain::<GraphSurfaceState>();
                        surface.highlight_create(&owner, index);
                        surface.menu_view(&owner).highlight
                    }) {
                        self.view.highlight = highlight;
                    }
                    took = true;
                }
                "Keyboard/Enter" if current == "graph-create-popup" => {
                    return Some(self.choose(session, None));
                }
                _ => {}
            }
        }
        took.then_some(Ok(()))
    }

    /// Slint keeps its create and enum popovers 8 px inside the canvas;
    /// the context menu is placed by the shared popup rules instead.
    fn popover_origin(&self, bounds: [f32; 4]) -> [f32; 2] {
        let (width, height) = match self.current {
            Some("graph-create-popup") => (
                300.0,
                (76.0 + 20.0 * self.view.rows.len() as f32).min(360.0),
            ),
            Some("graph-enum-popup") => (
                200.0,
                (8.0 + 20.0 * self.view.enum_options.len() as f32).min(320.0),
            ),
            _ => return self.point,
        };
        [
            self.point[0].clamp(8.0, (bounds[2] - width - 8.0).max(8.0)),
            self.point[1].clamp(8.0, (bounds[3] - height - 8.0).max(8.0)),
        ]
    }

    pub fn publish(
        &mut self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        elements: &Elements,
        collections: &mut UiCollectionRows,
        bounds: [f32; 4],
    ) {
        if (self.current == Some("graph-create-popup") && !self.view.create_open)
            || (self.current == Some("graph-enum-popup") && !self.view.enum_open)
        {
            self.current = None;
        }
        text(commands, document, "graph-create-filter", &self.view.filter);
        flag(
            commands,
            document,
            "graph-create-has-filter",
            !self.view.filter.is_empty(),
        );
        collections.publish(
            commands,
            document,
            "graph-create-options",
            self.view
                .rows
                .iter()
                .enumerate()
                .map(|(index, row)| {
                    UiCollectionRow::new(&row.kind)
                        .text("label", &row.label)
                        .text("category", &row.category)
                        .text(
                            "class",
                            if self.view.highlight == index {
                                "highlighted"
                            } else {
                                ""
                            },
                        )
                })
                .collect(),
        );
        collections.publish(
            commands,
            document,
            "graph-enum-options",
            self.view
                .enum_options
                .iter()
                .enumerate()
                .map(|(index, row)| {
                    UiCollectionRow::new(&row.value)
                        .text("label", &row.label)
                        .text(
                            "class",
                            if self.view.enum_highlight == index {
                                "highlighted"
                            } else {
                                ""
                            },
                        )
                        .text("tone", if row.selected { "current" } else { "" })
                })
                .collect(),
        );
        if let Some(key) = self.enum_focus.take()
            && let Some(popup) = elements.get("graph-enum-popup")
        {
            let key = commands.text_key(&key);
            commands.try_focus_collection_item(popup, key, "graph-enum-option");
        }
        let anchor = elements.get("graph-menu-anchor");
        if let Some(anchor) = anchor.filter(|_| self.current.is_some()) {
            // Restated every frame: the popover follows its own height as
            // the filter changes how many rows it holds.
            let [x, y] = self.popover_origin(bounds);
            geometry::rect(
                commands,
                anchor,
                crate::graph_projection::GraphRect {
                    x,
                    y,
                    width: 1.0,
                    height: 0.0,
                },
            );
        }
        if self.shown != self.current {
            if let Some(old) = self.shown.and_then(|id| elements.get(id)) {
                commands.close_popup(old);
            }
            if let Some(popup) = self.current.and_then(|id| elements.get(id)) {
                commands.open_popup(popup, anchor);
                self.shown = self.current;
            } else if self.current.is_none() {
                self.shown = None;
            }
        }
    }
}
