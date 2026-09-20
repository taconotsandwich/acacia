use acacia_editor::{session::AssetCreation, state::EditorPanelSnapshot};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui::script::{UiActionEvent, UiCollectionRow, UiCollectionRows, UiPresentationCommands};
use acacia_ui_api::{UiActionKind, UiActionPayloadData, UiDocumentInstanceId, UiPointerButton};
use acacia_window::WindowMenuEntry;

use crate::{
    actions,
    authoring::{self, EditorAuthoring},
    elements::Elements,
    menus, presentation,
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
            self.target = None;
            let key = event.item_text_key().map(str::to_owned);
            let result = session.command(move |session| match key {
                Some(key) => session.select_node_for_context(&key),
                None => session.clear_selection(),
            })?;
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
        if id == "hierarchy-create"
            && matches!(
                event.kind(),
                UiActionKind::PointerEnter | UiActionKind::Command
            )
        {
            if let Some(popup) = elements.get("hierarchy-create-menu") {
                commands.declare_access(event.source());
                commands.open_popup(popup, Some(event.source()));
            }
            return Some(Ok(()));
        }
        if event.kind() != UiActionKind::Command
            || !matches!(
                id,
                "hierarchy-preset"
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
        if let Some(menu) = elements.get("hierarchy-menu") {
            commands.close_popup(menu);
        }
        let target = self.target.take()?;
        if !target.matches(&session.read().snapshot) {
            return Some(Err(
                "The hierarchy selection changed; the menu action was discarded.".into(),
            ));
        }
        if id == "hierarchy-preset" {
            return authoring::execute(event.item_text_key()?, session);
        }
        if id == "hierarchy-component" {
            self.component_picker = true;
            return Some(Ok(()));
        }
        if id == "hierarchy-rename" && target.selection.len() != 1 {
            return Some(Err("Select one node to rename.".into()));
        }
        let id = id.to_owned();
        Some(actions::result(session.command(
            move |session| match id.as_str() {
                "hierarchy-rename" => {
                    session.begin_node_rename(&target.selection[0]);
                    acacia_editor::session::EditorCommandResult::no_op(
                        "Rename started.",
                        "hierarchy",
                        vec![],
                    )
                }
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

    pub fn publish(
        &self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        snapshot: &EditorPanelSnapshot,
        authoring: &EditorAuthoring,
        rows: &mut UiCollectionRows,
    ) {
        let valid = self
            .target
            .as_ref()
            .is_some_and(|target| target.matches(snapshot));
        let selected = valid && !snapshot.selected_node_ids.is_empty();
        let single = selected && snapshot.selected_node_ids.len() == 1;
        let (_, mark) = acacia_editor::presentation::hierarchy::reparent_mark(snapshot);
        for (key, value) in [
            ("hierarchy-can-create", valid && snapshot.can_save_world),
            ("hierarchy-can-edit", selected),
            ("hierarchy-can-edit-single", single),
            ("hierarchy-can-rename", single),
            (
                "hierarchy-can-add-component",
                single
                    && snapshot.inspector_target_type == "node"
                    && snapshot.inspector_selection_count == 1,
            ),
            ("hierarchy-can-reparent", single && !mark.is_empty()),
            ("hierarchy-has-mark", !mark.is_empty()),
        ] {
            presentation::flag(commands, document, key, value);
        }
        presentation::text(commands, document, "hierarchy-mark", &mark);
        presentation::text(
            commands,
            document,
            "hierarchy-reparent-label",
            &if mark.is_empty() {
                "Move Marked Here (nothing marked)".into()
            } else {
                format!("Move Marked Here ({mark})")
            },
        );
        let capabilities =
            acacia_editor::project_capabilities::editor_package_capabilities_for_project(
                std::path::Path::new(&snapshot.project_path),
            );
        let entries = menus::nodes::create_entries(snapshot, capabilities, authoring)
            .into_iter()
            .enumerate()
            .map(|(index, entry)| match entry {
                WindowMenuEntry::Item(item) => UiCollectionRow::new(&item.id)
                    .text("name", &item.label)
                    .flag("enabled", valid && item.enabled_for(false))
                    .flag("item", true)
                    .flag("separator", false),
                _ => UiCollectionRow::new(format!("separator:{index}"))
                    .text("name", "")
                    .flag("enabled", false)
                    .flag("item", false)
                    .flag("separator", true),
            })
            .collect();
        rows.publish(commands, document, "hierarchy-create", entries);
    }
}
