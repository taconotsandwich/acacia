use std::sync::Arc;

use crate::{
    ik_authoring::{IKEdit, IKPanelView, IKRow, IKRowKind},
    presentation::retarget::path_label,
    session::IKEditing,
};
use acacia_editor::{presentation::options::ReferenceOptionRow, state::EditorPanelSnapshot};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui_api::{UIElementId, UIEventId, UIEventPhase};
use acacia_ui_script::UIActionEvent;

use super::{run, stamp};
use acacia_editor_ui::reference_field::{ReferenceField, ReferenceTarget};

/// One reference of the panel, for as long as the document stays as the picker
/// found it.
struct IkReference {
    path: String,
    stamp: String,
}

impl ReferenceTarget for IkReference {
    fn current(&self, snapshot: &EditorPanelSnapshot) -> bool {
        snapshot
            .extensions
            .get::<IKPanelView>()
            .is_some_and(|view| stamp(view) == self.stamp)
    }

    fn commit(&self, session: &SessionHandle, value: &str) -> Result<(), acacia_editor_ui::actions::ShellActionError> {
        use acacia_editor_ui::actions::ShellActionError;
        let snapshot = session.read().snapshot;
        let view = snapshot
            .extensions
            .get::<IKPanelView>()
            .filter(|view| stamp(view) == self.stamp)
            .ok_or_else(|| ShellActionError::refused("The graph changed while this list was open."))?;
        let node = view
            .node
            .ok_or_else(|| ShellActionError::refused("Select an inverse kinematics node."))?;
        let path = self.path.clone();
        let value = value.to_owned();
        let outcome = run(session, move |session| {
            let edit = IKEdit::Set {
                path: &path,
                value: &value,
            };
            Ok(session.edit_ik_field(node, edit))
        });
        outcome.unwrap_or_else(|| Err(ShellActionError::refused("Editor session has stopped.")))
    }

    fn options(&self, snapshot: &EditorPanelSnapshot) -> Option<Vec<ReferenceOptionRow>> {
        let view = snapshot.extensions.get::<IKPanelView>();
        let row = view.and_then(|view| view.rows.iter().find(|row| row.path == self.path));
        Some(view.zip(row).map_or_else(Vec::new, |(view, row)| rows(view, row)))
    }
}

fn rows(view: &IKPanelView, row: &IKRow) -> Vec<ReferenceOptionRow> {
    let leaf = |label: &str, value: String| ReferenceOptionRow {
        label: label.to_owned(),
        value,
        ..ReferenceOptionRow::default()
    };
    match row.kind {
        IKRowKind::Bone => view.bones.as_ref().map_or_else(Vec::new, |pose| {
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
        IKRowKind::Variable { data_type, required } => {
            let none = (!required).then(|| leaf("None", String::new()));
            let variables = view
                .variables
                .iter()
                .filter(|variable| variable.data_type == data_type)
                .map(|variable| leaf(&variable.name, variable.id.to_string()));
            none.into_iter().chain(variables).collect()
        }
        IKRowKind::Choice(choices) => choices
            .iter()
            .map(|choice| leaf(choice, (*choice).to_owned()))
            .collect(),
        _ => Vec::new(),
    }
}

/// The reference field a press in the panel asks to open.
pub(in crate::shell::animation) fn reference_field(
    event: &UIActionEvent,
    session: &SessionHandle,
) -> Option<(ReferenceField, UIElementId)> {
    if event.what() != (UIEventId::Command, UIEventPhase::End) || event.authored_id() != "ik-pick" {
        return None;
    }
    let path = event.item_text_key()?.to_owned();
    let snapshot = session.read().snapshot;
    let view = snapshot.extensions.get::<IKPanelView>()?;
    let row = view.rows.iter().find(|row| row.path == path)?;
    let field = ReferenceField {
        kind: "list".into(),
        filter: String::new(),
        value: row.value.clone(),
        target: Arc::new(IkReference {
            path,
            stamp: stamp(view),
        }),
    };
    Some((field, event.source()))
}
