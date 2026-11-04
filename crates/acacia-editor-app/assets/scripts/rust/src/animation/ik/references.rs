use std::sync::Arc;

use acacia_core::{Asset, AssetId};
use acacia_editor::{
    ik_authoring::{IkEdit, IkPanelView, IkRow, IkRowKind},
    presentation::{options::ReferenceOptionRow, retarget::path_label},
    retarget_authoring::Skeleton,
    state::EditorPanelSnapshot,
};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui::script::UiActionEvent;
use acacia_ui_api::{UiElementId, UiEventId, UiEventPhase};

use super::{run, stamp};
use crate::reference_field::{ReferenceField, ReferenceTarget};

/// One reference of the panel, for as long as the document stays as the picker
/// found it. No row path means the skeleton.
struct IkReference {
    path: Option<String>,
    stamp: String,
}

impl ReferenceTarget for IkReference {
    fn current(&self, snapshot: &EditorPanelSnapshot) -> bool {
        snapshot
            .ik_panel
            .as_ref()
            .is_some_and(|view| stamp(view) == self.stamp)
    }

    fn commit(&self, session: &SessionHandle, value: &str) -> Result<(), String> {
        let snapshot = session.read().snapshot;
        let view = snapshot
            .ik_panel
            .as_ref()
            .filter(|view| stamp(view) == self.stamp)
            .ok_or("The graph changed while this list was open.")?;
        let value = value.to_owned();
        let outcome = match self.path.clone() {
            None => {
                let asset: AssetId = value
                    .parse()
                    .map_err(|_| "An animation graph needs a skeleton.".to_owned())?;
                run(session, move |session| Ok(session.set_ik_skeleton(asset)))
            }
            Some(path) => {
                let node = view.node.ok_or("Select an inverse kinematics node.")?;
                run(session, move |session| {
                    let edit = IkEdit::Set {
                        path: &path,
                        value: &value,
                    };
                    Ok(session.edit_ik_field(node, edit))
                })
            }
        };
        outcome.unwrap_or_else(|| Err("Editor session has stopped.".into()))
    }

    fn options(&self, snapshot: &EditorPanelSnapshot) -> Option<Vec<ReferenceOptionRow>> {
        let path = self.path.as_ref()?;
        let view = snapshot.ik_panel.as_ref();
        let row = view.and_then(|view| view.rows.iter().find(|row| row.path == *path));
        Some(
            view.zip(row)
                .map_or_else(Vec::new, |(view, row)| rows(view, row)),
        )
    }
}

fn rows(view: &IkPanelView, row: &IkRow) -> Vec<ReferenceOptionRow> {
    let leaf = |label: &str, value: String| ReferenceOptionRow {
        label: label.to_owned(),
        value,
        ..ReferenceOptionRow::default()
    };
    match row.kind {
        IkRowKind::Bone => view.bones.as_ref().map_or_else(Vec::new, |pose| {
            pose.bones
                .iter()
                .map(|bone| ReferenceOptionRow {
                    label: bone.path.last().cloned().unwrap_or_default(),
                    value: bone.index.to_string(),
                    path: path_label(&bone.path),
                    depth: bone.path.len().saturating_sub(1) as i32,
                    ..ReferenceOptionRow::default()
                })
                .collect()
        }),
        IkRowKind::Variable {
            data_type,
            required,
        } => {
            let none = (!required).then(|| leaf("None", String::new()));
            let variables = view
                .variables
                .iter()
                .filter(|variable| variable.data_type == data_type)
                .map(|variable| leaf(&variable.name, variable.id.to_string()));
            none.into_iter().chain(variables).collect()
        }
        IkRowKind::Choice(choices) => choices
            .iter()
            .map(|choice| leaf(choice, (*choice).to_owned()))
            .collect(),
        _ => Vec::new(),
    }
}

/// The reference field a press in the panel asks to open.
pub(in crate::animation) fn reference_field(
    event: &UiActionEvent,
    session: &SessionHandle,
) -> Option<(ReferenceField, UiElementId)> {
    if event.what() != (UiEventId::Command, UiEventPhase::End) {
        return None;
    }
    let path = match event.authored_id() {
        "ik-skeleton" => None,
        "ik-pick" => Some(event.item_text_key()?.to_owned()),
        _ => return None,
    };
    let snapshot = session.read().snapshot;
    let view = snapshot.ik_panel.as_ref()?;
    let (kind, filter, value) = match &path {
        None => (
            "asset",
            Skeleton::TYPE_NAME,
            view.skeleton.map(|id| id.to_string()).unwrap_or_default(),
        ),
        Some(path) => {
            let row = view.rows.iter().find(|row| row.path == *path)?;
            ("list", "", row.value.clone())
        }
    };
    let field = ReferenceField {
        kind: kind.into(),
        filter: filter.into(),
        value,
        target: Arc::new(IkReference {
            path,
            stamp: stamp(view),
        }),
    };
    Some((field, event.source()))
}
