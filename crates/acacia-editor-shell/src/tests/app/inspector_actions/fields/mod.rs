use super::*;

#[derive(Clone, Debug, Eq, PartialEq)]
enum RecordedReferenceEdit {
    Component {
        node_id: String,
        owner: String,
        field: String,
        type_id: Option<u64>,
    },
    Script {
        node_id: String,
        owner: String,
        field: String,
        type_id: Option<u64>,
    },
}

#[derive(Default)]
struct RecordingEditor {
    edits: Vec<RecordedReferenceEdit>,
}

impl ReferenceTypeEditor for RecordingEditor {
    type Output = ();

    fn set_component_reference_type(
        &mut self,
        node_id: &str,
        owner: &str,
        field: &str,
        type_id: Option<u64>,
    ) {
        self.edits.push(RecordedReferenceEdit::Component {
            node_id: node_id.to_string(),
            owner: owner.to_string(),
            field: field.to_string(),
            type_id,
        });
    }

    fn set_script_reference_type(
        &mut self,
        node_id: &str,
        owner: &str,
        field: &str,
        type_id: Option<u64>,
    ) {
        self.edits.push(RecordedReferenceEdit::Script {
            node_id: node_id.to_string(),
            owner: owner.to_string(),
            field: field.to_string(),
            type_id,
        });
    }
}

#[test]
fn serialized_reference_picker_routes_the_exact_type_id_and_owner_kind() {
    let exact_type = u64::MAX - 17;
    let mut editor = RecordingEditor::default();

    commit_reference_type(
        &mut editor,
        "node-7",
        "Game.Owner",
        "target",
        selected_reference_type(&exact_type.to_string()).unwrap(),
        false,
    );
    commit_reference_type(
        &mut editor,
        "node-7",
        "Game.Script",
        "target",
        selected_reference_type("42").unwrap(),
        true,
    );
    commit_reference_type(
        &mut editor,
        "node-7",
        "Game.Script",
        "target",
        selected_reference_type("0").unwrap(),
        true,
    );

    assert_eq!(
        editor.edits,
        [
            RecordedReferenceEdit::Component {
                node_id: "node-7".to_string(),
                owner: "Game.Owner".to_string(),
                field: "target".to_string(),
                type_id: Some(exact_type),
            },
            RecordedReferenceEdit::Script {
                node_id: "node-7".to_string(),
                owner: "Game.Script".to_string(),
                field: "target".to_string(),
                type_id: Some(42),
            },
            RecordedReferenceEdit::Script {
                node_id: "node-7".to_string(),
                owner: "Game.Script".to_string(),
                field: "target".to_string(),
                type_id: None,
            },
        ]
    );
    assert!(selected_reference_type("-1").is_err());
    assert!(selected_reference_type("not-a-type-id").is_err());

    let mut session = acacia_editor::session::EditorSession::new();
    let component_result = commit_reference_type(
        &mut session,
        "missing-node",
        "Game.Owner",
        "target",
        Some(exact_type),
        false,
    );
    let script_result = commit_reference_type(
        &mut session,
        "missing-node",
        "Game.Script",
        "target",
        Some(exact_type),
        true,
    );
    assert!(
        component_result
            .message
            .starts_with("Component edit blocked:"),
        "{}",
        component_result.message,
    );
    assert!(
        script_result.message.starts_with("Script edit blocked:"),
        "{}",
        script_result.message,
    );
}

#[test]
fn inspector_row_stamp_matches_the_slint_row_stamp_concatenation() {
    // Must byte-for-byte match `FieldEditorRow.row-stamp` in inspector.slint
    // (target-id + "\n" + target-type + "\n" + component + "\n" + field-key +
    // "\n" + raw-value), with an empty raw-value: every commit path that
    // reports a field error (transform/component/script/asset scalar edits)
    // only ever reaches a "text"/"vec2"/"vec3"/"euler" row, none of which
    // populate `raw_value` (see dock/sinks/inspector.rs's InspectorRow
    // construction -- only "asset"/"node"/"flags" rows set it).
    assert_eq!(
        inspector_row_stamp("node-1", "node", "", "rotation"),
        "node-1\nnode\n\nrotation\n"
    );
    assert_eq!(
        inspector_row_stamp("node-1", "node", "AudioListener", "gain"),
        "node-1\nnode\nAudioListener\ngain\n"
    );
}
