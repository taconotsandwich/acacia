use acacia_editor::dock::controller::DockWindow;
use acacia_editor_host::{
    graph_surface::{ContextAction, GraphMenuView},
    session_thread::SessionHandle,
};
use acacia_ui::script::{UiActionEvent, UiCollectionRow, UiCollectionRows, UiPresentationCommands};
use acacia_ui_api::{UiActionKind, UiDocumentInstanceId};
use acacia_window::{WindowId, WindowInputFrames};

use super::geometry;
use crate::{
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
    pub(super) fn context_menu(&self, clipboard: bool) -> acacia_window::WindowMenu {
        let context = match self.kind.as_str() {
            "node" => vec![
                ("copy", "Copy"),
                ("duplicate", "Duplicate"),
                ("delete", "Delete"),
                ("disconnect", "Disconnect All"),
            ],
            "edge" => vec![("delete", "Delete Wire")],
            "port" => vec![("disconnect", "Disconnect All")],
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
                .map(|(key, label)| {
                    acacia_window::WindowMenuEntry::Item(acacia_window::WindowMenuItem::new(
                        key,
                        label,
                        key != "paste" || clipboard,
                    ))
                })
                .collect(),
        )
    }

    pub fn cancel(&mut self, session: &SessionHandle) -> bool {
        let changed = self.current.take().is_some();
        self.context = None;
        self.enum_focus = None;
        if let Some(owner) = self.owner.clone() {
            session
                .with_services(move |services| services.graph_surface().close_window_menus(&owner));
        }
        changed
    }

    pub fn open_create(&mut self, session: &SessionHandle, point: [f32; 2]) {
        let Some(owner) = self.owner.clone() else {
            return;
        };
        self.cancel(session);
        session.with_services(move |services| {
            services
                .graph_surface()
                .open_create(&services.session().borrow(), &owner, point)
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
                let snapshot = session.graph_snapshot()?;
                let surface = [
                    (point[0] - snapshot.view.pan[0]) / snapshot.view.zoom,
                    (point[1] - snapshot.view.pan[1]) / snapshot.view.zoom,
                ];
                let (kind, _) =
                    services
                        .graph_surface()
                        .open_context(&mut session, &owner, surface);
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
        if event.kind() == UiActionKind::PopupClosed && self.current == Some(event.authored_id()) {
            self.cancel(session);
            return Some(Ok(()));
        }
        let owner = self.owner.clone()?;
        if event.authored_id() == "graph-enum-popup" && event.kind() == UiActionKind::PopupOpened {
            self.enum_focus = self
                .view
                .enum_options
                .get(self.view.enum_highlight)
                .map(|option| option.value.clone());
            return Some(Ok(()));
        }
        if event.authored_id() == "graph-enum-option" && event.kind() == UiActionKind::Focus {
            let index = self
                .view
                .enum_options
                .iter()
                .position(|option| Some(option.value.as_str()) == event.item_text_key())?
                as i32;
            session.with_services(move |services| {
                services.graph_surface().highlight_enum(&owner, index)
            })?;
            return Some(Ok(()));
        }
        if event.authored_id() == "graph-create-filter" {
            if event.kind() == UiActionKind::TextChanged {
                let filter = event.text()?.to_owned();
                session.with_services(move |services| {
                    services.graph_surface().filter_create(&owner, &filter)
                })?;
                return Some(Ok(()));
            }
            if event.kind() == UiActionKind::Submit {
                return Some(self.choose(session, None));
            }
        }
        if event.kind() != UiActionKind::Command {
            return None;
        }
        match event.authored_id() {
            "graph-create" => {
                self.open_create(session, [bounds[2] / 2.0, bounds[3] / 2.0]);
                Some(Ok(()))
            }
            "graph-delete" => {
                Some(crate::actions::result(session.command(|session| {
                    session.delete_selected_graph_elements().0
                })?))
            }
            "graph-create-option" | "graph-enum-option" => {
                Some(self.choose(session, event.item_text_key().map(str::to_owned)))
            }
            "graph-property-enum" => {
                let (node, property) = event
                    .item_text_key()?
                    .strip_prefix("property:")?
                    .split_once(':')?;
                let node = node.to_owned();
                let property = property.to_owned();
                self.cancel(session);
                // The node's property position is stable for the captured revision.
                let point = session.with_services(move |services| {
                    let session = services.session().borrow();
                    let snapshot = session.graph_snapshot()?;
                    let projection =
                        acacia_editor_host::graph_surface::project_graph_snapshot(&snapshot)
                            .ok()?;
                    let row = projection
                        .properties
                        .iter()
                        .find(|row| row.node.to_string() == node && row.property == property)?;
                    let point = [
                        row.x * snapshot.view.zoom + snapshot.view.pan[0],
                        (row.y + 30.0) * snapshot.view.zoom + snapshot.view.pan[1],
                    ];
                    services
                        .graph_surface()
                        .open_enum(&session, &owner, &node, &property, point);
                    Some(point)
                })??;
                self.point = point;
                self.current = Some("graph-enum-popup");
                Some(Ok(()))
            }
            "graph-context-command" => self.choose_context(event.item_text_key()?, session, bounds),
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
            "paste" | "frame" | "select-all" => None,
            _ => return None,
        };
        self.current = None;
        let key = key.to_owned();
        Some(session.with_services(move |services| {
            let mut session = services.session().borrow_mut();
            let Some(snapshot) = session
                .graph_snapshot()
                .filter(|graph| (graph.asset_id, graph.revision) == context)
            else {
                return Err("The graph changed; the menu edit was discarded.".into());
            };
            let result = if let Some(action) = action {
                services
                    .graph_surface()
                    .context_command(&mut session, &owner, action)
            } else if key == "frame" {
                services
                    .graph_surface()
                    .frame_selection(&mut session, [bounds[2], bounds[3]])
            } else if key == "select-all" {
                session.select_graph_elements(services.graph_surface().selectable_elements(), false)
            } else {
                services.graph_surface().paste_at(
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
            crate::actions::result(result)
        })?)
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
                let result = match current {
                    Some("graph-create-popup") => services.graph_surface().create_from_palette(
                        &mut session,
                        &owner,
                        key.as_deref(),
                    ),
                    Some("graph-enum-popup") => {
                        services
                            .graph_surface()
                            .choose_enum(&mut session, &owner, key.as_deref())
                    }
                    _ => return Ok(()),
                };
                services
                    .render()
                    .refresh_editor(&mut session, &result.refresh_hints);
                crate::actions::result(result)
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
        let key = frame.key_transitions().iter().find(|key| key.pressed)?;
        let owner = self.owner.clone()?;
        match key.control_path.as_str() {
            "Keyboard/Escape" => {
                self.cancel(session);
            }
            "Keyboard/ArrowDown" | "Keyboard/ArrowUp" if current == "graph-create-popup" => {
                let delta = if key.control_path == "Keyboard/ArrowDown" {
                    1
                } else {
                    -1
                };
                let index = self.view.highlight as i32 + delta;
                session.with_services(move |services| {
                    services.graph_surface().highlight_create(&owner, index);
                });
            }
            "Keyboard/Enter" if current == "graph-create-popup" => {
                return Some(self.choose(session, None))
            }
            _ => return None,
        }
        Some(Ok(()))
    }

    pub fn publish(
        &mut self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        elements: &Elements,
        collections: &mut UiCollectionRows,
        clipboard: bool,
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
            "graph-create-empty",
            self.view.rows.is_empty(),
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
                })
                .collect(),
        );
        if let Some(key) = self.enum_focus.take() {
            if let Some(popup) = elements.get("graph-enum-popup") {
                let key = commands.text_key(&key);
                commands.try_focus_collection_item(popup, key, "graph-enum-option");
            }
        }
        collections.publish(
            commands,
            document,
            "graph-context",
            self.context_menu(clipboard)
                .entries
                .iter()
                .enumerate()
                .map(|(index, entry)| crate::menus::row(index, entry, false))
                .collect(),
        );
        if self.shown != self.current {
            if let Some(old) = self.shown.and_then(|id| elements.get(id)) {
                commands.close_popup(old);
            }
            if let Some(popup) = self.current.and_then(|id| elements.get(id)) {
                let anchor = elements.get("graph-menu-anchor");
                if let Some(anchor) = anchor {
                    geometry::rect(
                        commands,
                        anchor,
                        acacia_editor_host::graph_projection::GraphRect {
                            x: self.point[0],
                            y: self.point[1],
                            width: 1.0,
                            height: 1.0,
                        },
                    );
                }
                commands.open_popup(popup, anchor);
                self.shown = self.current;
            } else if self.current.is_none() {
                self.shown = None;
            }
        }
    }
}
