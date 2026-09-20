use acacia_ui::script::{UiCollectionRow, UiCollectionRows};
use std::collections::HashSet;

use acacia_editor::{
    asset_tree,
    presentation::{assets, hierarchy},
    state::EditorPanelSnapshot,
};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui::script::{arena_slice, arena_str, UiActionEvent, UiPresentationCommands};
use acacia_ui_api::{UiActionKind, UiActionPayloadData, UiDocumentInstanceId, UiValueData};

use crate::{elements::Elements, presentation};

pub fn publish(
    commands: &mut UiPresentationCommands,
    document: UiDocumentInstanceId,
    snapshot: &EditorPanelSnapshot,
    elements: &Elements,
    collections: &mut UiCollectionRows,
) {
    let hierarchy = &snapshot.presentation.hierarchy;
    let rename = acacia_editor::presentation::rename::RenameSession::world(snapshot);
    let nodes = hierarchy_rows(snapshot);
    let records = nodes
        .iter()
        .map(|row| {
            let parent = if hierarchy.filter.trim().is_empty() {
                snapshot
                    .nodes
                    .iter()
                    .find(|node| node.id == row.id)
                    .and_then(|node| node.parent_id.clone())
            } else {
                None
            };
            UiCollectionRow::new(&row.id)
                .parent(parent)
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
                .text("class", if row.active { "" } else { "inactive" })
        })
        .collect();
    let updated = collections.publish(commands, document, "nodes", records);
    if let Some(tree) = elements.get("hierarchy") {
        if updated {
            for row in &nodes {
                let key = commands.text_key(&row.id);
                commands.try_set_tree_expanded(tree, key, !hierarchy.collapsed.contains(&row.id));
            }
        }
        let selected: Vec<_> = snapshot
            .selected_node_ids
            .iter()
            .filter(|id| nodes.iter().any(|row| &row.id == *id))
            .map(|id| commands.text_key(id))
            .collect();
        commands.set_selected_keys(tree, &selected);
    }
    presentation::text(commands, document, "hierarchy-filter", &hierarchy.filter);
    presentation::text(
        commands,
        document,
        "asset-filter",
        &snapshot.presentation.assets.filter,
    );
    presentation::text(
        commands,
        document,
        "asset-folder",
        &snapshot.asset_browser_folder,
    );

    let folders = asset_tree::folder_tree(&snapshot.assets);
    let rows = folders
        .iter()
        .map(|folder| {
            UiCollectionRow::new(&folder.path)
                .parent(
                    (!folder.path.is_empty())
                        .then(|| asset_tree::asset_parent_folder(&folder.path)),
                )
                .text(
                    "name",
                    if folder.path.is_empty() {
                        "Assets"
                    } else {
                        &folder.name
                    },
                )
        })
        .collect();
    let updated = collections.publish(commands, document, "folders", rows);
    if let Some(tree) = elements.get("folders") {
        if updated {
            for folder in &folders {
                let key = commands.text_key(&folder.path);
                commands.try_set_tree_expanded(tree, key, true);
            }
        }
        let key = commands.text_key(&snapshot.asset_browser_folder);
        commands.set_selected_key(tree, Some(key));
    }
    let assets = assets::filtered_assets_in_folder(
        &snapshot.assets,
        &snapshot.asset_browser_folder,
        &snapshot.presentation.assets.filter,
    );
    let rows = assets
        .into_iter()
        .map(|asset| {
            UiCollectionRow::new(&asset.id)
                .text("name", &asset.name)
                .text("kind", &asset.kind)
                .text("state", assets::asset_state_label(&asset.lifecycle_state))
        })
        .collect();
    collections.publish(commands, document, "assets", rows);
    if let Some(view) = elements.get("assets") {
        let key = (!snapshot.selected_asset_id.is_empty())
            .then(|| commands.text_key(&snapshot.selected_asset_id));
        commands.set_selected_key(view, key);
    }
}

pub fn handle(event: &UiActionEvent, session: &SessionHandle) -> Option<Result<(), String>> {
    match (event.authored_id(), event.payload()?) {
        ("hierarchy", UiActionPayloadData::Selection(selection)) => {
            let keys = arena_slice(event.arena(), selection.selected_keys)?;
            let selected: HashSet<_> = keys
                .iter()
                .filter_map(|key| arena_str(event.arena(), key.text))
                .collect();
            let snapshot = session.read();
            let rows = hierarchy_rows(&snapshot.snapshot);
            let projected: HashSet<_> = rows
                .iter()
                .filter(|row| row.selected)
                .map(|row| row.id.as_str())
                .collect();
            // Collection reconciliation reports the filtered selection too.
            // Copying it back would clear nodes hidden by the search field.
            if selected == projected {
                return Some(Ok(()));
            }
            let response = session.dispatch(crate::actions::select_nodes(event, selection));
            return Some(if response.is_success() {
                Ok(())
            } else {
                Err(response.message)
            });
        }
        ("hierarchy-filter", UiActionPayloadData::Text(text)) => {
            let text = arena_str(event.arena(), text)?.to_owned();
            session
                .with_session(move |session| session.presentation_mut().hierarchy.filter = text)?;
        }
        ("asset-filter", UiActionPayloadData::Text(text)) => {
            let text = arena_str(event.arena(), text)?.to_owned();
            session.with_session(move |session| session.presentation_mut().assets.filter = text)?;
        }
        ("hierarchy-row", UiActionPayloadData::Value(value))
            if event.kind() == UiActionKind::ValueChanged =>
        {
            let UiValueData::Boolean(expanded) = value.data().ok()? else {
                return None;
            };
            let key = event.item_text_key()?.to_owned();
            session.with_session(move |session| {
                if expanded.get() {
                    session.presentation_mut().hierarchy.collapsed.remove(&key);
                } else {
                    session.presentation_mut().hierarchy.collapsed.insert(key);
                }
            })?;
        }
        ("folders", UiActionPayloadData::Selection(selection)) => {
            let keys = arena_slice(event.arena(), selection.selected_keys)?;
            let folder = arena_str(event.arena(), keys.first()?.text)?.to_owned();
            if folder == session.read().snapshot.asset_browser_folder {
                return Some(Ok(()));
            }
            let result =
                session.command(move |session| session.set_asset_browser_folder(&folder))?;
            return Some(crate::actions::result(result));
        }
        ("assets", UiActionPayloadData::Selection(selection)) => {
            let keys = arena_slice(event.arena(), selection.selected_keys)?;
            let id = arena_str(event.arena(), keys.first()?.text)?.to_owned();
            if id == session.read().snapshot.selected_asset_id {
                return Some(Ok(()));
            }
            let result = session.command(move |session| session.select_asset(&id))?;
            return Some(crate::actions::result(result));
        }
        _ => return None,
    }
    Some(Ok(()))
}

fn hierarchy_rows(snapshot: &EditorPanelSnapshot) -> Vec<hierarchy::HierarchyRow> {
    hierarchy::flatten_hierarchy(
        &snapshot.nodes,
        &snapshot.selected_node_id,
        &HashSet::new(),
        &snapshot.selected_node_ids.iter().cloned().collect(),
        &snapshot.presentation.hierarchy.filter,
        &hierarchy::hierarchy_issue_summaries(&snapshot.diagnostics),
    )
}
