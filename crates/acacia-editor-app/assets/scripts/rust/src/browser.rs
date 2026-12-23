use acacia_editor::{
    presentation::{hierarchy, rename::RenameSession},
    state::EditorPanelSnapshot,
};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui_api::{UICollectionKey, UIEvent, UIPointerButton, UIPropertyId};
use acacia_ui_controls::{TreeDropTarget, TreeDropZone};
use acacia_ui_mount::dom::{Document, UICollectionRow, UICollectionRows};

use crate::{
    component_icons::{self, IconImages, IconView},
    play_games, presentation, ui_event,
};
use acacia_node::EditorIcons;

/// The deepest row indent the tree shows.
const DEPTHS: i32 = 16;

/// What the ids of the role switch's radios start with, before the name of the
/// role each views the Hierarchy as.
const ROLE_RADIO: &str = "hierarchy-role-";

/// Publishes the world rows as Slint paints them. `press` is the row a
/// pointer press holds and, once it drags, where it would drop.
pub fn publish(
    doc: &Document<'_>,
    snapshot: &EditorPanelSnapshot,
    press: Option<(&str, Option<TreeDropTarget>)>,
    collections: &mut UICollectionRows,
    icons: &mut IconImages,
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
                .text(
                    "tone",
                    if row.active && row.outside_role.is_none() {
                        ""
                    } else {
                        "inactive"
                    },
                )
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
    let changed = collections.publish(doc, "nodes", records);
    icons.publish(
        doc,
        IconView {
            image: "hierarchy-icon-image",
            container: "hierarchy-icon",
        },
        rows.iter().map(|row| (row.id.as_str(), row.icon_token.as_str())),
        &snapshot.assets,
        changed,
    );
    presentation::flag(doc, "hierarchy-has-mark", !mark.is_empty());
    presentation::text(doc, "hierarchy-mark", &mark);
    presentation::text(doc, "hierarchy-filter", filter);
    for role in hierarchy::VIEWED_ROLES {
        let chosen = snapshot.presentation.hierarchy.role == role;
        presentation::flag(doc, &format!("{ROLE_RADIO}{}", role.as_str()), chosen);
    }
    publish_games(doc, snapshot, collections);
    let drag = if !filter.is_empty() {
        "filtered"
    } else if target.is_some() {
        "dragging"
    } else {
        ""
    };
    presentation::text(doc, "hierarchy-drag", drag);
}

/// Publishes the picker of the game the Hierarchy and the Inspector show,
/// which stands in for the role switch during Play. It offers the games that
/// run, those without a window too.
fn publish_games(doc: &Document<'_>, snapshot: &EditorPanelSnapshot, collections: &mut UICollectionRows) {
    let focused = play_games::focused(snapshot);
    presentation::flag(doc, "hierarchy-games", focused.is_some());
    let Some(focused) = focused else {
        return;
    };
    let options = snapshot
        .play_instances
        .iter()
        .filter(|game| game.is_running() || game.name == focused.name)
        .map(|game| {
            UICollectionRow::new(game.name.as_str()).text("label", format!("{} ({})", game.name, game.role.as_str()))
        })
        .collect();
    collections.publish(doc, "hierarchy-game-options", options);
    if let Some(field) = doc.get_element_by_id("hierarchy-game") {
        let _ = field.set_selected_key(Some(&UICollectionKey::Text(focused.name.clone())));
    }
}

/// What hovering a row says, as Slint's hierarchy row does: its issues, why
/// the viewed role does not load it, then how many scripts it runs, or nothing
/// at all.
pub(crate) fn row_tooltip(row: &hierarchy::HierarchyRow) -> String {
    let scripts = match row.script_count {
        ..=0 => String::new(),
        1 => "1 script".to_owned(),
        count => format!("{count} scripts"),
    };
    let outside = row.outside_role.as_deref().unwrap_or_default();
    [row.issue_tooltip.as_str(), outside, scripts.as_str()]
        .into_iter()
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) fn handle_tree_panel_action(
    event: &UIEvent,
    session: &SessionHandle,
    filter_id: &str,
    disclosure_id: &str,
    set_filter: fn(&mut acacia_editor::session::EditorSession, String),
    toggle_disclosure: fn(&mut acacia_editor::session::EditorSession, &str),
) -> Option<Result<(), crate::actions::ShellActionError>> {
    let id = event.authored_id();
    if id == filter_id && event.event_type() == "input" && event.subject() == UIPropertyId::TEXT.value() {
        let text = ui_event::text(event)?.to_owned();
        session.with_session(move |session| set_filter(session, text))?;
        return Some(Ok(()));
    }
    // The chevron folds its row, as Slint's DisclosureChevron does.
    if id == disclosure_id
        && event.event_type() == "click"
        && event
            .as_pointer()
            .is_some_and(|pointer| pointer.button == UIPointerButton::Primary)
    {
        let key = ui_event::item_text_key(event)?.to_owned();
        session.with_session(move |session| toggle_disclosure(session, &key))?;
        return Some(Ok(()));
    }
    None
}

pub fn handle(event: &UIEvent, session: &SessionHandle) -> Option<Result<(), crate::actions::ShellActionError>> {
    if event.event_type() == "change"
        && event.changed() == Some(UIPropertyId::VALUE)
        && let Some(name) = event.authored_id().strip_prefix(ROLE_RADIO)
        && let Some(role) = hierarchy::VIEWED_ROLES.into_iter().find(|role| role.as_str() == name)
    {
        session.with_session(move |session| session.presentation_mut().hierarchy.role = role)?;
        return Some(Ok(()));
    }
    if event.authored_id() == "hierarchy-game" && event.changed() == Some(UIPropertyId::SELECTED_KEYS) {
        let [UICollectionKey::Text(game)] = ui_event::keys(event)? else {
            return None;
        };
        return Some(play_games::focus(session, game.clone()));
    }
    handle_tree_panel_action(
        event,
        session,
        "hierarchy-filter",
        "hierarchy-disclosure",
        |session, text| session.presentation_mut().hierarchy.filter = text,
        |session, key| session.presentation_mut().hierarchy.toggle(key),
    )
}
