use acacia_editor::{
    presentation::asset_structure::AssetStructurePanel, state::EditorPanelSnapshot,
};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui::script::{
    arena_slice, arena_str, UiActionEvent, UiCollectionRow, UiCollectionRows,
    UiPresentationCommands,
};
use acacia_ui_api::{UiActionKind, UiActionPayloadData, UiDocumentInstanceId, UiValueData};

use crate::{elements::Elements, presentation};

pub mod authoring;

pub fn publish(
    commands: &mut UiPresentationCommands,
    document: UiDocumentInstanceId,
    snapshot: &EditorPanelSnapshot,
    elements: &Elements,
    collections: &mut UiCollectionRows,
) {
    // The tree owns folding; supply the complete outline so collapsing a row
    // does not destroy its descendants or their selection.
    let mut expanded = snapshot.clone();
    expanded.presentation.asset_structure.collapsed.clear();
    let panel = AssetStructurePanel::from_snapshot(&expanded);
    let rename =
        acacia_editor::presentation::rename::RenameSession::ui_element(snapshot, &panel.asset_id);
    let mut ancestors = Vec::new();
    let mut rows = Vec::new();
    for (index, row) in panel.rows.iter().enumerate() {
        ancestors.truncate(row.depth as usize);
        // Missing authoring identities are display-only rows until the user
        // prepares the document. Never turn a positional key into an edit id.
        let key = row_key(index, &row.id);
        rows.push(
            UiCollectionRow::new(&key)
                .parent(ancestors.last().cloned())
                .text("name", &row.name)
                .flag(
                    "label-visible",
                    !rename.is_some_and(|edit| edit.target == row.id),
                )
                .flag("renaming", rename.is_some_and(|edit| edit.target == row.id))
                .text(
                    "rename-text",
                    rename
                        .filter(|edit| edit.target == row.id)
                        .map_or("", |edit| edit.text.as_str()),
                )
                .text(
                    "issues",
                    if row.issue_count > 0 {
                        row.issue_count.to_string()
                    } else {
                        String::new()
                    },
                )
                .text("class", if row.active { "" } else { "inactive" }),
        );
        ancestors.push(key);
    }
    collections.publish(commands, document, "structure-rows", rows);
    if let Some(tree) = elements.get("asset-structure") {
        for (index, row) in panel.rows.iter().enumerate() {
            let key = commands.text_key(&row_key(index, &row.id));
            commands.try_set_tree_expanded(
                tree,
                key,
                !snapshot
                    .presentation
                    .asset_structure
                    .collapsed
                    .contains(&row.id),
            );
        }
        let key = (!panel.selected_id.is_empty()).then(|| commands.text_key(&panel.selected_id));
        commands.set_selected_key(tree, key);
    }
    for (key, value) in [
        ("structure-name", panel.name.as_str()),
        ("structure-kind", panel.kind.label()),
        ("structure-status", panel.status.as_str()),
        (
            "structure-filter",
            snapshot.presentation.asset_structure.filter.as_str(),
        ),
    ] {
        presentation::text(commands, document, key, value);
    }
}

pub fn handle(event: &UiActionEvent, session: &SessionHandle) -> Option<Result<(), String>> {
    match (event.authored_id(), event.kind(), event.payload()?) {
        ("structure-filter", UiActionKind::TextChanged, UiActionPayloadData::Text(text)) => {
            let text = arena_str(event.arena(), text)?.to_owned();
            session.with_session(move |session| {
                session.presentation_mut().asset_structure.filter = text
            })?;
        }
        ("structure-row", UiActionKind::ValueChanged, UiActionPayloadData::Value(value)) => {
            let UiValueData::Boolean(expanded) = value.data().ok()? else {
                return None;
            };
            let id = event.item_text_key()?.to_owned();
            if id.starts_with("unidentified:") {
                return Some(Ok(()));
            }
            session.with_session(move |session| {
                let collapsed = &mut session.presentation_mut().asset_structure.collapsed;
                if expanded.get() {
                    collapsed.remove(&id);
                } else {
                    collapsed.insert(id);
                }
            })?;
        }
        (
            "asset-structure",
            UiActionKind::SelectionChanged,
            UiActionPayloadData::Selection(selection),
        ) => {
            let keys = arena_slice(event.arena(), selection.selected_keys)?;
            let id = arena_str(event.arena(), keys.first()?.text)?.to_owned();
            if id.starts_with("unidentified:") {
                return Some(Ok(()));
            }
            if id
                == session
                    .read()
                    .snapshot
                    .presentation
                    .structure_selection
                    .element_id
            {
                return Some(Ok(()));
            }
            return Some(crate::actions::result(
                session.command(move |session| session.select_asset_structure_row(&id))?,
            ));
        }
        _ => return None,
    }
    Some(Ok(()))
}

fn row_key(index: usize, id: &str) -> String {
    if id.is_empty() {
        format!("unidentified:{index}")
    } else {
        id.to_owned()
    }
}
