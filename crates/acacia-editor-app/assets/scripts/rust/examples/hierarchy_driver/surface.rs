use super::{
    fault,
    protocol::{
        DriverErrorCode, DriverErrorProjection, UiDiagnosticProjection, UiHierarchyRowProjection,
    },
};
use acacia_core::Entity;
use acacia_editor_host::session_thread::SessionHandle;
use acacia_test_host::runtime_host::ApplicationHost;
use acacia_ui::{UiBindingValue, UiCollectionRecord, UiDocumentStore, UiSelectionKey};
use acacia_ui_api::{UiCollectionFieldId, UiCollectionId};

pub(super) fn point(
    host: &ApplicationHost,
    canvas: Entity,
    key: &str,
    vertical: f32,
) -> Result<[f32; 2], DriverErrorProjection> {
    let world = host.world().ok_or_else(|| failed("application stopped"))?;
    let store = world.resource::<UiDocumentStore>();
    let document = store
        .get(canvas)
        .ok_or_else(|| failed("editor document is not mounted"))?;
    let tree = document
        .element_handle("hierarchy")
        .ok_or_else(|| failed("hierarchy is missing"))?;
    let row = document
        .collection_item_handle(tree, &UiSelectionKey::Text(key.into()), "hierarchy-row")
        .ok_or_else(|| failed(format!("hierarchy row {key} is not mounted")))?;
    let rect = acacia_ui::presentation_element_rect(world, document, row)
        .map_err(|error| failed(format!("{error:?}")))?;
    if rect.width.get() <= 0.0 || rect.height.get() <= 0.0 {
        return Err(failed("hierarchy row has no hit area"));
    }
    Ok([
        rect.x + rect.width.get() * 0.5,
        rect.y + rect.height.get() * vertical,
    ])
}

pub(super) fn hierarchy(
    host: &ApplicationHost,
    canvas: Entity,
    session: &SessionHandle,
) -> Result<Vec<UiHierarchyRowProjection>, DriverErrorProjection> {
    let world = host.world().ok_or_else(|| failed("application stopped"))?;
    let store = world.resource::<UiDocumentStore>();
    let document = store
        .get(canvas)
        .ok_or_else(|| failed("editor document is not mounted"))?;
    let tree = document
        .element_handle("hierarchy")
        .ok_or_else(|| failed("hierarchy is missing"))?;
    let rows = acacia_ui::presentation_collection(document, UiCollectionId::from_name("nodes"))
        .map_err(|error| failed(format!("{error:?}")))?;
    let selected = acacia_ui::presentation_selected_keys(document, tree)
        .map_err(|error| failed(format!("{error:?}")))?;
    let snapshot = session.read().snapshot;
    let metadata = acacia_editor::presentation::hierarchy::world_hierarchy_rows(&snapshot);
    rows.iter()
        .enumerate()
        .map(|(index, row)| {
            let UiSelectionKey::Text(id) = &row.key else {
                return Err(failed("hierarchy key is not text"));
            };
            let model = metadata
                .iter()
                .find(|node| node.id == *id)
                .ok_or_else(|| failed("published hierarchy key is not in the session"))?;
            Ok(UiHierarchyRowProjection {
                id: id.clone(),
                name: text(row, "name")?,
                depth: model.depth,
                selected: selected.contains(&row.key),
                index: index as i32,
                has_children: rows
                    .iter()
                    .any(|child| child.parent.as_ref() == Some(&row.key)),
                expanded: !model.has_children
                    || acacia_ui::presentation_tree_expanded(document, tree, &row.key)
                        .map_err(|error| failed(format!("{error:?}")))?,
                active: text(row, "class")? != "inactive",
                script_count: model.script_count,
                issue_count: model.issue_count,
                issue_tooltip: model.issue_tooltip.clone(),
                icon_token: model.icon_token.clone(),
            })
        })
        .collect()
}

pub(super) fn diagnostics(
    host: &ApplicationHost,
    canvas: Entity,
    session: &SessionHandle,
) -> Result<Vec<UiDiagnosticProjection>, DriverErrorProjection> {
    let world = host.world().ok_or_else(|| failed("application stopped"))?;
    let store = world.resource::<UiDocumentStore>();
    let document = store
        .get(canvas)
        .ok_or_else(|| failed("editor document is not mounted"))?;
    let rows = acacia_ui::presentation_collection(document, UiCollectionId::from_name("logs"))
        .map_err(|error| failed(format!("{error:?}")))?;
    let snapshot = session.read().snapshot;
    rows.iter()
        .map(|row| {
            let UiSelectionKey::Text(key) = &row.key else {
                return Err(failed("diagnostic key is not text"));
            };
            let record = snapshot
                .log_panel
                .rows
                .iter()
                .find(|record| record.index.to_string() == *key)
                .ok_or_else(|| failed("published diagnostic key is not in the session"))?;
            Ok(UiDiagnosticProjection {
                level: text(row, "level")?,
                detail: record.detail.clone(),
                summary: text(row, "summary")?,
                source: text(row, "source")?,
            })
        })
        .collect()
}

fn text(row: &UiCollectionRecord, name: &str) -> Result<String, DriverErrorProjection> {
    match row.field(UiCollectionFieldId::from_name(name)) {
        Some(UiBindingValue::Text(text)) => Ok(text.clone()),
        _ => Err(failed(format!(
            "published hierarchy field {name} is not text"
        ))),
    }
}

pub(super) fn drag_active(
    host: &ApplicationHost,
    canvas: Entity,
) -> Result<bool, DriverErrorProjection> {
    let world = host.world().ok_or_else(|| failed("application stopped"))?;
    let store = world.resource::<UiDocumentStore>();
    let document = store
        .get(canvas)
        .ok_or_else(|| failed("editor document is not mounted"))?;
    let cue = document
        .element_handle("tree-drop")
        .ok_or_else(|| failed("drag cue is missing"))?;
    acacia_ui::presentation_visible(document, cue).map_err(|error| failed(format!("{error:?}")))
}

fn failed(message: impl Into<String>) -> DriverErrorProjection {
    fault(DriverErrorCode::ProjectionFailed, message)
}
