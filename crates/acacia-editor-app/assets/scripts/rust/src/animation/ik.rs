use std::collections::BTreeMap;

use acacia_editor::{
    ik_authoring::{IkEdit, IkPanelView, IkRow, IkRowKind, selected_ik_node},
    session::{
        EditorCommandErrorKind, EditorCommandResult, EditorCommandStatus, EditorRefreshHint,
        EditorSession,
    },
    state::EditorPanelSnapshot,
};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui::script::{UiActionEvent, UiCollectionRow, UiCollectionRows, UiPresentationCommands};
use acacia_ui_api::{UiDocumentInstanceId, UiEventId, UiEventPhase};
use acacia_window::WindowInputFrames;

use crate::presentation::{flag, text};

mod references;
mod viewport;
pub(super) use references::reference_field;

/// What is typed into a row but not yet committed, by row path, with the stamp of
/// the panel it was typed against.
#[derive(Clone, Default)]
pub(super) struct IkPanel {
    drafts: BTreeMap<String, (String, String)>,
    grab: Option<viewport::Grab>,
}

/// Whether the panel, or the offer to open it, is in the Animation panel.
pub(super) fn in_view(snapshot: &EditorPanelSnapshot) -> bool {
    snapshot.ik_panel.is_some() || can_open(snapshot)
}

fn can_open(snapshot: &EditorPanelSnapshot) -> bool {
    snapshot.ik_panel.is_none()
        && snapshot
            .graph_editor
            .as_ref()
            .is_some_and(|graph| selected_ik_node(graph).is_some())
}

/// Two reads of the panel with this stamp edit the same node of the same document.
fn stamp(view: &IkPanelView) -> String {
    let node = view.node.map(|node| node.to_string()).unwrap_or_default();
    format!("{}/{node}/{}", view.asset_id, view.revision)
}

pub(super) fn publish(
    commands: &mut UiPresentationCommands,
    document: UiDocumentInstanceId,
    snapshot: &EditorPanelSnapshot,
    collections: &mut UiCollectionRows,
) {
    let view = snapshot.ik_panel.as_ref();
    flag(commands, document, "ik-can-open", can_open(snapshot));
    flag(commands, document, "ik-open", view.is_some());
    flag(
        commands,
        document,
        "ik-moved",
        view.is_some_and(|view| !view.moved.is_empty()),
    );
    let limit = view.and_then(|view| view.limit);
    flag(commands, document, "ik-limited", limit.is_some());
    text(commands, document, "ik-limit", limit.unwrap_or_default());
    let title = match view {
        Some(view) if view.node.is_some() => view.title.as_str(),
        _ => "Select an inverse kinematics node in the graph.",
    };
    text(commands, document, "ik-title", title);
    let skeleton = view.and_then(|view| view.skeleton).map(|id| id.to_string());
    let label = skeleton.as_deref().map_or("Choose skeleton", |id| {
        snapshot
            .assets
            .iter()
            .find(|asset| asset.id == id)
            .map_or(id, |asset| asset.path.as_str())
    });
    text(commands, document, "ik-skeleton", label);
    let rows = view.map_or_else(Vec::new, |view| {
        view.rows.iter().map(|row| item(view, row)).collect()
    });
    collections.publish(commands, document, "ik-rows", rows);
    let issues = view.map_or_else(Vec::new, |view| {
        view.issues
            .iter()
            .enumerate()
            .map(|(index, issue)| {
                UiCollectionRow::new(index.to_string()).text("message", issue.message.clone())
            })
            .collect()
    });
    collections.publish(commands, document, "ik-issues", issues);
}

fn item(view: &IkPanelView, row: &IkRow) -> UiCollectionRow {
    let value = match row.kind {
        IkRowKind::Bone => bone_label(view, &row.value),
        IkRowKind::Variable { .. } => variable_label(view, &row.value),
        IkRowKind::Toggle if row.value == "true" => "On".to_owned(),
        IkRowKind::Toggle => "Off".to_owned(),
        _ => row.value.clone(),
    };
    let heading = matches!(row.kind, IkRowKind::List | IkRowKind::Item);
    let is_pick = matches!(
        row.kind,
        IkRowKind::Bone | IkRowKind::Variable { .. } | IkRowKind::Choice(_)
    );
    let is_text = matches!(
        row.kind,
        IkRowKind::Number | IkRowKind::Integer | IkRowKind::Vector
    );
    UiCollectionRow::new(row.path.clone())
        .text("label", row.label.clone())
        .text("value", value)
        .text(
            "class",
            if row.depth > 0 && !heading {
                "ik-nested"
            } else {
                ""
            },
        )
        .flag("is-text", is_text)
        .flag("is-pick", is_pick)
        .flag("is-toggle", row.kind == IkRowKind::Toggle)
        .flag("is-list", row.kind == IkRowKind::List)
        .flag("can-bind", matches!(row.kind, IkRowKind::Variable { .. }))
        .flag("removable", row.removable)
}

fn bone_label(view: &IkPanelView, value: &str) -> String {
    if value.is_empty() {
        return "Choose bone".into();
    }
    let bone = value.parse::<usize>().ok().and_then(|index| {
        let bones = view.bones.as_ref()?;
        bones.bones.get(index)?.path.last().cloned()
    });
    bone.unwrap_or_else(|| format!("Bone {value}"))
}

fn variable_label(view: &IkPanelView, value: &str) -> String {
    if value.is_empty() {
        return "None".into();
    }
    let found = view
        .variables
        .iter()
        .find(|found| found.id.to_string() == value);
    found.map_or_else(|| "Missing variable".into(), |found| found.name.clone())
}

impl IkPanel {
    pub(super) fn cancel(&mut self) {
        self.drafts.clear();
    }

    pub(super) fn observe(&mut self, frames: &WindowInputFrames, session: &SessionHandle) {
        self.cancel_grab_on_escape(frames, session);
    }

    pub(super) fn handle(
        &mut self,
        event: &UiActionEvent,
        session: &SessionHandle,
    ) -> Option<Result<(), String>> {
        let id = event.authored_id();
        if !id.starts_with("ik-") {
            return None;
        }
        let command = event.what() == (UiEventId::Command, UiEventPhase::End);
        match id {
            "ik-edit" if command => return run(session, |session| Ok(session.open_ik_editor())),
            "ik-close" if command => {
                self.grab = None;
                self.drafts.clear();
                return run(session, |session| Ok(session.close_ik_editor()));
            }
            "ik-keep" if command => return run(session, |session| Ok(session.keep_ik_targets())),
            "ik-reset" if command => return run(session, |session| Ok(session.reset_ik_targets())),
            _ => {}
        }
        let snapshot = session.read().snapshot;
        let view = snapshot.ik_panel.as_ref();
        let node = view.and_then(|view| view.node);
        let (Some(view), Some(node), Some(path)) = (view, node, event.item_text_key()) else {
            return Some(Ok(()));
        };
        let path = path.to_owned();
        match id {
            "ik-text" => self.text_field(event, session, view, path),
            "ik-toggle" if command => {
                let row = view.rows.iter().find(|row| row.path == path);
                let value = row.is_some_and(|row| row.value == "true");
                run(session, move |session| {
                    let value = if value { "false" } else { "true" };
                    let edit = IkEdit::Set { path: &path, value };
                    Ok(session.edit_ik_field(node, edit))
                })
            }
            "ik-add" if command => run(session, move |session| {
                Ok(session.edit_ik_field(node, IkEdit::Add { path: &path }))
            }),
            "ik-remove" if command => run(session, move |session| {
                Ok(session.edit_ik_field(node, IkEdit::Remove { path: &path }))
            }),
            "ik-new-variable" if command => run(session, move |session| {
                Ok(session.bind_new_ik_variable(node, &path))
            }),
            _ => Some(Ok(())),
        }
    }

    /// A typed value commits when the field gives it up, unless the document moved
    /// under it, or it is what the row already holds.
    fn text_field(
        &mut self,
        event: &UiActionEvent,
        session: &SessionHandle,
        view: &IkPanelView,
        path: String,
    ) -> Option<Result<(), String>> {
        let current = stamp(view);
        match event.what() {
            (UiEventId::Focus, UiEventPhase::Start) | (UiEventId::Change, UiEventPhase::End) => {
                let typed = event.text().unwrap_or_default().to_owned();
                self.drafts.insert(path, (current, typed));
                Some(Ok(()))
            }
            (UiEventId::Submit, UiEventPhase::Cancel) | (UiEventId::Mount, UiEventPhase::End) => {
                self.drafts.remove(&path);
                Some(Ok(()))
            }
            (UiEventId::Submit, UiEventPhase::End) | (UiEventId::Focus, UiEventPhase::End) => {
                let Some((typed_against, value)) = self.drafts.remove(&path) else {
                    return Some(Ok(()));
                };
                let row = view.rows.iter().find(|row| row.path == path);
                if typed_against != current || row.is_none_or(|row| row.value == value) {
                    return Some(Ok(()));
                }
                let node = view.node?;
                run(session, move |session| {
                    let edit = IkEdit::Set {
                        path: &path,
                        value: &value,
                    };
                    Ok(session.edit_ik_field(node, edit))
                })
            }
            _ => Some(Ok(())),
        }
    }
}

fn run(
    session: &SessionHandle,
    action: impl FnOnce(&mut EditorSession) -> Result<EditorCommandResult, String> + Send + 'static,
) -> Option<Result<(), String>> {
    let result = session.command(move |session| match action(session) {
        Ok(result) => result,
        Err(message) => EditorCommandResult::failed(
            message,
            "ik",
            EditorCommandErrorKind::Validation,
            vec![EditorRefreshHint::Inspector],
        ),
    })?;
    session.with_services(|services| services.render().request_asset_preview(3));
    // An edit that changes nothing, as a picker choosing its own value does, is
    // not a failure to report.
    if result.status == EditorCommandStatus::NoOp {
        return Some(Ok(()));
    }
    Some(crate::actions::result(result))
}
