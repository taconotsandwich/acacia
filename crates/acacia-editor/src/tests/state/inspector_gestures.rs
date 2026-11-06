use super::*;
use crate::presentation::{
    asset_structure::AssetStructurePanel,
    inspector::{InspectorPanel, InspectorRow},
};
use crate::session::{EditorSession, InspectorFieldEdit};

fn row(session: &EditorSession, component: &str, key: &str) -> InspectorRow {
    let snapshot = session.snapshot();
    InspectorPanel::from_snapshot(&snapshot, &AssetStructurePanel::from_snapshot(&snapshot))
        .rows
        .into_iter()
        .find(|row| row.component == component && row.field_key == key)
        .unwrap()
}

#[test]
fn inspector_array_gestures_use_typed_rows_and_preserve_undo() {
    let id = Uuid::from_u128(1).to_string();
    let mut session = EditorSession::from_state(typed_array_state(&id));
    let field = |session: &EditorSession, key: &str| row(session, "TypedSample", key);
    let header = field(&session, "samples");
    assert!(
        session
            .edit_inspector_field(
                &header.stamp,
                InspectorFieldEdit::Array(ComponentArrayOp::Insert)
            )
            .is_success()
    );
    assert_eq!(field(&session, "samples").value, "4");
    assert!(
        !session
            .edit_inspector_field(
                &header.stamp,
                InspectorFieldEdit::Array(ComponentArrayOp::Insert)
            )
            .is_success()
    );
    let first = field(&session, "samples[0]");
    assert!(
        session
            .edit_inspector_field(&first.stamp, InspectorFieldEdit::Value("7.5"))
            .is_success()
    );
    assert_eq!(field(&session, "samples[0]").value, "7.500");
    session.undo();
    assert_eq!(field(&session, "samples[0]").value, "0.500");
    session.undo();
    assert_eq!(field(&session, "samples").value, "3");
}

#[test]
fn inspector_reference_type_commits_preserve_component_and_script_ownership() {
    for scripted in [false, true] {
        let (mut state, id, _, friendly) = if scripted {
            graph_reference_script_state()
        } else {
            graph_reference_component_state()
        };
        state.select_node(&id);
        let original = state.nodes[0].clone();
        let mut session = EditorSession::from_state(state);
        let owner = if scripted {
            "Game.OwnerScript"
        } else {
            "Owner"
        };
        let field = row(&session, owner, "target");
        assert_eq!(field.editor_kind, "reference-type");
        assert_eq!(field.script, scripted);
        let edited = session.edit_inspector_field(
            &field.stamp,
            InspectorFieldEdit::Value(&friendly.to_string()),
        );
        assert!(edited.is_success(), "{edited:?}");
        let node = &session.snapshot().nodes[0];
        let fields = if scripted {
            &node.scripts[owner]
        } else {
            &node.components[owner]
        };
        let rid = fields["target"].as_integer().unwrap() as u64;
        assert_eq!(node.refs.get(rid).unwrap().type_id(), friendly);
        let field = row(&session, owner, "target");
        assert!(
            !session
                .edit_inspector_field(&field.stamp, InspectorFieldEdit::Value("-1"))
                .is_success()
        );
        assert!(
            session
                .edit_inspector_field(&field.stamp, InspectorFieldEdit::Value("0"))
                .is_success()
        );
        let node = &session.snapshot().nodes[0];
        let fields = if scripted {
            &node.scripts[owner]
        } else {
            &node.components[owner]
        };
        assert_eq!(fields["target"].as_integer(), Some(0));
        session.undo();
        session.undo();
        assert_eq!(session.snapshot().nodes[0], original);
    }
}
