use acacia_binary::{Table, Value};

use super::*;
use crate::state::{Node, NodeDimension};

#[test]
fn inspector_uuid_section_enable_during_play_reaches_each_2d_runtime_component() {
    for (name, uuid) in [
        ("Camera2D", "72b0ca4f-439c-5763-a2e7-dcb40904e3d6"),
        ("Collider2D", "19686a11-69fc-5558-a140-5814e7c5f8a4"),
        ("AudioSource2D", "882b0ac4-1d46-5e74-8786-6ba6f13abe46"),
    ] {
        let mut state = super::super::play::lamp_state();
        let manifest = acacia_editor_manifest::build_builtin_manifest().unwrap();
        let descriptor = manifest
            .components
            .iter()
            .find(|entry| entry.name == name)
            .unwrap()
            .clone();
        assert_eq!(descriptor.id.to_string(), uuid);
        state.set_component_manifest(manifest);
        let mut node =
            Node::new_with_dimension(Uuid::new_v4().to_string(), "Camera", NodeDimension::D2);
        let id: Uuid = node.id.parse().unwrap();
        node.components
            .insert(name.into(), Value::Table(Table::new()));
        state.set_nodes(vec![node]);
        let (mut session, game) = playing_with(EditorSession::from_state(state));
        session.select_node(&id.to_string());
        session.set_play_world_view(Some(PlayWorldView {
            inspect: Some(id),
            ui_canvases: false,
        }));

        for enabled in [false, true] {
            // Runtime snapshots use canonical UUID keys and encoded field IDs.
            let mut runtime = game.lock().unwrap();
            let fields = runtime.nodes[0].components.remove(name).unwrap();
            runtime.nodes[0].components.insert(
                uuid.into(),
                acacia_node::file::encode_component_payload(&descriptor, fields).unwrap(),
            );
            drop(runtime);
            session.step_play_mode(1).unwrap();
            let panel = inspector(&session);
            let section = panel
                .rows
                .iter()
                .find(|row| row.editor_kind == "section-header" && row.field_key == uuid)
                .expect("the running Inspector header must supply the canonical UUID");
            let result = session.act_on_inspector_node(
                &panel.target.stamp,
                InspectorNodeAction::SetSectionEnabled {
                    section: &section.field_key,
                    enabled,
                },
            );
            assert!(result.is_success(), "{name}: {result:?}");
            let applied = game_node(&game, id);
            assert_eq!(
                acacia_node::component_table_enabled(applied.components[name].as_table().unwrap()),
                enabled
            );
            assert_eq!(applied.components.len(), 1);
        }
        assert_eq!(
            sent(&game),
            vec![(id, LiveNodeEdit::ComponentEnabled(name.into())); 2]
        );
        session.exit_play_mode().unwrap();
    }
}
