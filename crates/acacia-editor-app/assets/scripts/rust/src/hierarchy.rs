use acacia_editor::{session::AssetCreation, state::EditorPanelSnapshot};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui::script::{UiActionEvent, UiCollectionRows, UiPresentationCommands};
use acacia_ui_api::{UiActionKind, UiActionPayloadData, UiDocumentInstanceId, UiPointerButton};

use crate::{
    actions,
    authoring::{self, EditorAuthoring},
    elements::Elements,
    menus,
};

#[derive(Clone)]
struct Target {
    project: String,
    document: Option<String>,
    selection: Vec<String>,
}

impl Target {
    fn matches(&self, snapshot: &EditorPanelSnapshot) -> bool {
        self.project == snapshot.project_path
            && self.document == snapshot.world_document_path
            && self.selection == snapshot.selected_node_ids
            && !snapshot.play_session_state.is_active()
    }
}

#[derive(Clone, Default)]
pub struct Hierarchy {
    target: Option<Target>,
    component_picker: bool,
}

impl Hierarchy {
    pub fn take_component_picker(&mut self) -> bool {
        std::mem::take(&mut self.component_picker)
    }

    pub fn handle(
        &mut self,
        event: &UiActionEvent,
        session: &SessionHandle,
        elements: &Elements,
        commands: &mut UiPresentationCommands,
    ) -> Option<Result<(), String>> {
        let id = event.authored_id();
        let in_tree = id == "hierarchy"
            || event
                .action
                .collection_view
                .get()
                .is_some_and(|view| Some(view) == elements.get("hierarchy"));
        if in_tree
            && event.kind() == UiActionKind::PointerDown
            && matches!(event.payload(), Some(UiActionPayloadData::Pointer(pointer)) if pointer.button == UiPointerButton::Secondary)
        {
            // Only a row raises the menu, as in Slint: a press that misses
            // every row targets nothing and leaves the selection alone.
            self.target = None;
            let key = event.item_text_key()?.to_owned();
            let result = session.command(move |session| session.select_node_for_context(&key))?;
            if result.is_success() {
                let snapshot = session.read().snapshot;
                self.target = Some(Target {
                    project: snapshot.project_path.clone(),
                    document: snapshot.world_document_path.clone(),
                    selection: snapshot.selected_node_ids.clone(),
                });
            }
            return Some(actions::result(result));
        }
        let in_menu = event.action.collection_view.get().is_some_and(|view| {
            ["hierarchy-menu", "hierarchy-create-menu"]
                .iter()
                .any(|id| elements.get(id) == Some(view))
        });
        if !in_menu || id != "menu-command" {
            return None;
        }
        let key = event.item_text_key()?;
        if let Some(popup) = key.strip_prefix("submenu:") {
            if matches!(
                event.kind(),
                UiActionKind::PointerEnter | UiActionKind::Command
            ) {
                if let Some(popup) = elements.get(popup) {
                    commands.declare_access(event.source());
                    commands.open_popup(popup, Some(event.source()));
                }
                return Some(Ok(()));
            }
            return None;
        }
        if event.kind() != UiActionKind::Command {
            return None;
        }
        if let Some(menu) = elements.get("hierarchy-menu") {
            commands.close_popup(menu);
        }
        self.choose(key, session)
    }

    pub(crate) fn cancel(&mut self) {
        self.target = None;
    }

    pub(crate) fn choose(
        &mut self,
        id: &str,
        session: &SessionHandle,
    ) -> Option<Result<(), String>> {
        if !id.starts_with("node:")
            && !matches!(
                id,
                "hierarchy-create"
                    | "hierarchy-component"
                    | "hierarchy-rename"
                    | "hierarchy-duplicate"
                    | "hierarchy-save-asset"
                    | "hierarchy-mark"
                    | "hierarchy-reparent"
                    | "hierarchy-delete"
            )
        {
            return None;
        }
        let target = self.target.take()?;
        if !target.matches(&session.read().snapshot) {
            return Some(Err(
                "The hierarchy selection changed; the menu action was discarded.".into(),
            ));
        }
        if id.starts_with("node:") {
            return authoring::execute(id, session);
        }
        match id {
            // With no node declarations the submenu has nothing to open, so
            // choosing it only closes the menu, as in Slint.
            "hierarchy-create" => return Some(Ok(())),
            "hierarchy-component" => {
                self.component_picker = true;
                return Some(Ok(()));
            }
            "hierarchy-rename" => {
                let [node] = target.selection.as_slice() else {
                    return Some(Err("Select one node to rename.".into()));
                };
                let node = node.clone();
                session.with_session(move |session| session.begin_node_rename(&node))?;
                return Some(Ok(()));
            }
            _ => {}
        }
        let id = id.to_owned();
        Some(actions::result(session.command(
            move |session| match id.as_str() {
                "hierarchy-duplicate" => session.duplicate_node_selection(),
                "hierarchy-save-asset" => {
                    session.create_and_select_asset(AssetCreation::SelectedNode)
                }
                "hierarchy-mark" => session.mark_reparent_source(),
                "hierarchy-reparent" => session.move_marked_node_into_selected(),
                "hierarchy-delete" => session.delete_node_selection(),
                _ => unreachable!("handled hierarchy command"),
            },
        )?))
    }

    pub(crate) fn menu(
        &self,
        snapshot: &EditorPanelSnapshot,
        authoring: &EditorAuthoring,
    ) -> acacia_window::WindowMenu {
        use crate::menus::model::item;
        use acacia_window::{WindowMenu, WindowMenuEntry as Entry};
        let valid = self
            .target
            .as_ref()
            .is_some_and(|target| target.matches(snapshot));
        let count = snapshot.inspector_selection_count;
        let (_, mark) = acacia_editor::presentation::hierarchy::reparent_mark(snapshot);
        // Slint lists only the registered node declarations here, each enabled
        // when it may hang off the row the menu was raised on.
        let dimension = acacia_editor::presentation::selection::create_target_dimension(snapshot);
        let create = &authoring.declarations.nodes;
        let create = if create.is_empty() {
            item("hierarchy-create", "Create Child Node", valid, None, true)
        } else {
            let mut menu = WindowMenu::new(
                "hierarchy-create-menu",
                "Create Child Node",
                create
                    .iter()
                    .map(|node| {
                        item(
                            &format!("node:{}", node.id),
                            &node.title,
                            valid && (node.dimension == "general" || node.dimension == dimension),
                            None,
                            true,
                        )
                    })
                    .collect(),
            );
            menu.enabled = valid;
            Entry::Menu(menu)
        };
        WindowMenu::new(
            "hierarchy-menu",
            "Hierarchy",
            vec![
                create,
                item(
                    "hierarchy-component",
                    "Add Component…",
                    valid && !snapshot.selected_node_ids.is_empty() && count <= 1,
                    None,
                    true,
                ),
                Entry::Separator,
                item(
                    "hierarchy-rename",
                    "Rename",
                    valid && count == 1,
                    None,
                    true,
                ),
                item("hierarchy-duplicate", "Duplicate", valid, None, true),
                item(
                    "hierarchy-save-asset",
                    "Save as Node Asset",
                    valid && count == 1,
                    None,
                    true,
                ),
                item(
                    "hierarchy-mark",
                    "Mark for Reparent (or drag a row to move it directly)",
                    valid,
                    None,
                    true,
                ),
                item(
                    "hierarchy-reparent",
                    &if mark.is_empty() {
                        "Move Marked Here (nothing marked)".into()
                    } else {
                        format!("Move Marked Here ({mark})")
                    },
                    valid && !mark.is_empty(),
                    None,
                    true,
                ),
                Entry::Separator,
                item("hierarchy-delete", "Delete", valid, None, true),
            ],
        )
    }

    pub fn publish(
        &self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        snapshot: &EditorPanelSnapshot,
        authoring: &EditorAuthoring,
        rows: &mut UiCollectionRows,
    ) {
        let root = self.menu(snapshot, authoring);
        for popup in ["hierarchy-menu", "hierarchy-create-menu"] {
            let entries = menus::find(std::slice::from_ref(&root), popup)
                .map(|menu| {
                    menu.entries
                        .iter()
                        .enumerate()
                        .map(|(index, entry)| menus::row(index, entry, false))
                        .collect()
                })
                .unwrap_or_default();
            rows.publish(commands, document, popup, entries);
        }
    }
}
