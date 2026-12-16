use acacia_editor::{
    presentation::{hierarchy, rename::RenameSession},
    state::EditorPanelSnapshot,
};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui_api::{
    UIActionPayloadData, UIDocumentInstanceId, UIEventId, UIEventPhase, UIPointerButton, UIPropertyId,
};
use acacia_ui_controls::{TreeDropTarget, TreeDropZone};
use acacia_ui_script::{UIActionEvent, UICollectionRow, UICollectionRows, UIPresentationCommands};

use crate::{
    component_icons::{self, IconImages, IconView},
    elements::Elements,
    presentation,
};
use acacia_script_rs::script::EditorIcons;

/// The deepest row indent the tree shows.
const DEPTHS: i32 = 16;

/// Publishes the world rows as Slint paints them. `press` is the row a
/// pointer press holds and, once it drags, where it would drop.
pub fn publish(
    commands: &mut UIPresentationCommands,
    document: UIDocumentInstanceId,
    snapshot: &EditorPanelSnapshot,
    press: Option<(&str, Option<TreeDropTarget>)>,
    collections: &mut UICollectionRows,
    icons: &mut IconImages,
    elements: &Elements,
) {
    let filter = &snapshot.presentation.hierarchy.filter;
    let rename = RenameSession::world(snapshot);
    let (marked, mark) = hierarchy::reparent_mark(snapshot);
    let (held, target) = press.unwrap_or_default();
    let rows = hierarchy::world_hierarchy_rows(snapshot);
    let records = rows
        .iter()
        .map(|row| {
            let renaming = rename.is_some_and(|edit| edit.target == row.id);
            let zone = target
                .filter(|target| target.index as i32 == row.index)
                .map(|target| target.zone);
            // A drop inside paints over the selection, the selection over the
            // hover; while a press holds a row, only that row stays hovered.
            let fill = if zone == Some(TreeDropZone::Inside) {
                "drop-inside"
            } else if row.selected {
                "selected"
            } else if press.is_none() {
                "hoverable"
            } else if row.id == held {
                "grabbed"
            } else {
                ""
            };
            UICollectionRow::new(&row.id)
                .text("icon", component_icons::token(&row.icon_token, EditorIcons::DOCUMENT))
                .text("name", &row.name)
                .text("fill", fill)
                .number("depth", f64::from(row.depth.clamp(0, DEPTHS)))
                .text("tone", if row.active { "" } else { "inactive" })
                .text("tooltip", row_tooltip(row))
                .text("chevron-tooltip", if row.expanded { "Collapse" } else { "Expand" })
                .text("chevron", if row.expanded { "expanded" } else { "collapsed" })
                .text(
                    "rename-text",
                    rename
                        .filter(|edit| edit.target == row.id)
                        .map_or("", |edit| edit.text.as_str()),
                )
                .flag("has-children", row.has_children)
                .flag("label-visible", !renaming)
                .flag("renaming", renaming)
                .flag("marked", row.id == marked)
                .flag("warn", row.issue_count > 0)
                .flag("drop-before", zone == Some(TreeDropZone::Before))
                .flag("drop-after", zone == Some(TreeDropZone::After))
        })
        .collect();
    let refresh = collections.publish(commands, document, "nodes", records);
    icons.publish(
        commands,
        IconView {
            view: elements.get("hierarchy"),
            image: "hierarchy-icon-image",
            container: "hierarchy-icon",
        },
        rows.iter().map(|row| (row.id.as_str(), row.icon_token.as_str())),
        &snapshot.assets,
        refresh,
    );
    presentation::flag(commands, document, "hierarchy-has-mark", !mark.is_empty());
    presentation::text(commands, document, "hierarchy-mark", &mark);
    presentation::text(commands, document, "hierarchy-filter", filter);
    let drag = if !filter.is_empty() {
        "filtered"
    } else if target.is_some() {
        "dragging"
    } else {
        ""
    };
    presentation::text(commands, document, "hierarchy-drag", drag);
}

/// What hovering a row says, as Slint's hierarchy row does: its issues, then
/// how many scripts it runs, or nothing at all.
pub(crate) fn row_tooltip(row: &hierarchy::HierarchyRow) -> String {
    let scripts = match row.script_count {
        ..=0 => String::new(),
        1 => "1 script".to_owned(),
        count => format!("{count} scripts"),
    };
    [row.issue_tooltip.as_str(), scripts.as_str()]
        .into_iter()
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) fn handle_tree_panel_action(
    event: &UIActionEvent,
    session: &SessionHandle,
    filter_id: &str,
    disclosure_id: &str,
    set_filter: fn(&mut acacia_editor::session::EditorSession, String),
    toggle_disclosure: fn(&mut acacia_editor::session::EditorSession, &str),
) -> Option<Result<(), crate::actions::ShellActionError>> {
    match (event.authored_id(), event.payload()?) {
        (id, UIActionPayloadData::Value(_))
            if id == filter_id
                && event.what() == (UIEventId::Input, UIEventPhase::End)
                && event.subject() == UIPropertyId::TEXT.value() =>
        {
            let text = event.text()?.to_owned();
            session.with_session(move |session| set_filter(session, text))?;
        }
        // The chevron folds its row, as Slint's DisclosureChevron does.
        (id, UIActionPayloadData::Pointer(pointer))
            if id == disclosure_id
                && event.what() == (UIEventId::Click, UIEventPhase::End)
                && pointer.button == UIPointerButton::Primary =>
        {
            let key = event.item_text_key()?.to_owned();
            session.with_session(move |session| toggle_disclosure(session, &key))?;
        }
        _ => return None,
    }
    Some(Ok(()))
}

pub fn handle(event: &UIActionEvent, session: &SessionHandle) -> Option<Result<(), crate::actions::ShellActionError>> {
    handle_tree_panel_action(
        event,
        session,
        "hierarchy-filter",
        "hierarchy-disclosure",
        |session, text| session.presentation_mut().hierarchy.filter = text,
        |session, key| session.presentation_mut().hierarchy.toggle(key),
    )
}
