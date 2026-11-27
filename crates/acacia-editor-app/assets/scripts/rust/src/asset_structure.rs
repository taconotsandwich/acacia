use acacia_editor::{
    presentation::{asset_structure::AssetStructurePanel, hierarchy::HierarchyRow},
    state::EditorPanelSnapshot,
};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui::script::{UiActionEvent, UiCollectionRow, UiCollectionRows, UiPresentationCommands};
use acacia_ui_api::{
    UiActionPayloadData, UiDocumentInstanceId, UiEventId, UiEventPhase, UiPointerButton,
    UiPropertyId,
};
use acacia_ui_controls::{TreeDropTarget, TreeDropZone};

use crate::presentation;

pub mod authoring;

/// The deepest row indent the stylesheet spells out.
const DEPTHS: i32 = 16;

/// A row the structure shows.
pub(crate) struct Shown {
    /// The row's fold key: its element id, or its place in the outline for an
    /// element without one, so each element folds on its own.
    pub key: String,
    pub row: HierarchyRow,
    /// Where the editor session counts this row, for a drop on it.
    pub core: usize,
}

/// The structure as Slint shows it. Slint folds every element without an id
/// under one shared key (`asset_structure.slint:300` toggles `row.id`), so
/// folding one folds them all; each element folds on its own here.
pub(crate) fn rows(snapshot: &EditorPanelSnapshot) -> (AssetStructurePanel, Vec<Shown>) {
    let collapsed = &snapshot.presentation.asset_structure.collapsed;
    if !snapshot.presentation.asset_structure.filter.is_empty() {
        // A filtered structure lists its matches flat and folds nothing.
        let panel = AssetStructurePanel::from_snapshot(snapshot);
        let rows = panel
            .rows
            .iter()
            .enumerate()
            .map(|(index, row)| Shown {
                key: row_key(index, &row.id),
                row: row.clone(),
                core: index,
            })
            .collect();
        return (panel, rows);
    }
    let mut outline = snapshot.clone();
    outline.presentation.asset_structure.collapsed.clear();
    let panel = AssetStructurePanel::from_snapshot(&outline);
    let mut rows = Vec::new();
    // The depth under which rows are folded away here, and in the session's
    // own list, which folds by element id alone.
    let (mut hidden, mut core_hidden) = (None::<i32>, None::<i32>);
    let mut core = 0;
    for (index, row) in panel.rows.iter().enumerate() {
        if core_hidden.is_some_and(|depth| row.depth <= depth) {
            core_hidden = None;
        }
        if hidden.is_some_and(|depth| row.depth <= depth) {
            hidden = None;
        }
        let key = row_key(index, &row.id);
        let core_shown = core_hidden.is_none();
        if hidden.is_none() {
            let mut row = row.clone();
            row.expanded = !collapsed.contains(&key);
            if row.has_children && !row.expanded {
                hidden = Some(row.depth);
            }
            rows.push(Shown { key, row, core });
        }
        if core_shown {
            if row.has_children && collapsed.contains(&row.id) {
                core_hidden = Some(row.depth);
            }
            core += 1;
        }
    }
    (panel, rows)
}

/// Publishes the structure rows as Slint paints them. `press` is the row a
/// pointer press holds and, once it drags, where it would drop.
pub fn publish(
    commands: &mut UiPresentationCommands,
    document: UiDocumentInstanceId,
    snapshot: &EditorPanelSnapshot,
    press: Option<(&str, Option<TreeDropTarget>)>,
    collections: &mut UiCollectionRows,
) {
    let (panel, shown) = rows(snapshot);
    let rename = acacia_editor::presentation::rename::RenameSession::asset_element(
        snapshot,
        &panel.asset_id,
    );
    let (held, target) = press.unwrap_or_default();
    let records = shown
        .iter()
        .enumerate()
        .map(|(index, Shown { key, row, .. })| {
            // Slint's rename field and selected fill match an element without
            // an id whenever nothing is renamed or selected
            // (`asset_structure.slint:235, 310, 319`); only a named element
            // takes them here.
            let named = !row.id.is_empty();
            let renaming = named && rename.is_some_and(|edit| edit.target == row.id);
            let zone = target
                .filter(|target| target.index == index)
                .map(|target| target.zone);
            let fill = if zone == Some(TreeDropZone::Inside) {
                "drop-inside"
            } else if named && row.selected {
                "selected"
            } else if press.is_none() {
                "hoverable"
            } else if key == held {
                "grabbed"
            } else {
                ""
            };
            UiCollectionRow::new(key)
                .text("name", &row.name)
                .text("fill", fill)
                .text("indent", format!("depth-{}", row.depth.clamp(0, DEPTHS)))
                .text("tone", if row.active { "" } else { "inactive" })
                .text("tooltip", crate::browser::row_tooltip(row))
                .text(
                    "chevron-tooltip",
                    if row.expanded { "Collapse" } else { "Expand" },
                )
                .text(
                    "chevron",
                    if row.expanded {
                        "expanded"
                    } else {
                        "collapsed"
                    },
                )
                .text(
                    "rename-text",
                    rename
                        .filter(|_| renaming)
                        .map_or("", |edit| edit.text.as_str()),
                )
                .flag("has-children", row.has_children)
                .flag("label-visible", !renaming)
                .flag("renaming", renaming)
                .flag("warn", row.issue_count > 0)
                .flag("drop-before", zone == Some(TreeDropZone::Before))
                .flag("drop-after", zone == Some(TreeDropZone::After))
        })
        .collect();
    collections.publish(commands, document, "structure-rows", records);
    let filter = &snapshot.presentation.asset_structure.filter;
    // Slint's rows show the grab cursor only where a drag may start.
    let drag = if !panel.authorable || !filter.is_empty() {
        "filtered"
    } else if target.is_some() {
        "dragging"
    } else {
        ""
    };
    let detail = if panel.name.is_empty() {
        panel.status.clone()
    } else {
        format!("{} | {}", panel.kind.label(), panel.name)
    };
    presentation::text(commands, document, "structure-drag", drag);
    presentation::text(commands, document, "structure-detail", &detail);
    presentation::text(commands, document, "structure-filter", filter);
}

pub fn handle(event: &UiActionEvent, session: &SessionHandle) -> Option<Result<(), String>> {
    match (event.authored_id(), event.payload()?) {
        ("structure-filter", UiActionPayloadData::Value(_))
            if event.changed() == Some(UiPropertyId::TEXT) =>
        {
            let text = event.text()?.to_owned();
            session.with_session(move |session| {
                session.presentation_mut().asset_structure.filter = text
            })?;
        }
        // The chevron folds its row, as Slint's DisclosureChevron does.
        ("structure-disclosure", UiActionPayloadData::Pointer(pointer))
            if event.what() == (UiEventId::Click, UiEventPhase::End)
                && pointer.button == UiPointerButton::Primary =>
        {
            let key = event.item_text_key()?.to_owned();
            session.with_session(move |session| {
                session.presentation_mut().asset_structure.toggle(&key)
            })?;
        }
        _ => return None,
    }
    Some(Ok(()))
}

/// Escape in the filter lets go of the keyboard and keeps the filter, as
/// Slint's `FlatField` does: it puts back its bound text, which its own
/// edits set.
pub fn cancel(event: &UiActionEvent, commands: &mut UiPresentationCommands) -> bool {
    let cancel = event.what() == (UiEventId::Submit, UiEventPhase::Cancel)
        && event.authored_id() == "structure-filter";
    if cancel {
        commands.clear_focus(event.window());
    }
    cancel
}

/// The element a row key names: none for an element without an id.
pub(crate) fn element(key: &str) -> &str {
    if key.starts_with("unidentified:") {
        ""
    } else {
        key
    }
}

fn row_key(index: usize, id: &str) -> String {
    if id.is_empty() {
        format!("unidentified:{index}")
    } else {
        id.to_owned()
    }
}
