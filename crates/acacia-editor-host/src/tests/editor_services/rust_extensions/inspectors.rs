use super::*;
use acacia_editor::{
    presentation::{asset_structure::AssetStructurePanel, inspector::InspectorPanel},
    session::{EditorSession, InspectorFieldEdit},
    state::{Node, ScriptBehaviorEntry, ScriptDimension},
};

const TURRET: &str = "script://GameAssembly/Game.Turret";

fn count(session: &EditorSession, name: &str) -> Option<i64> {
    session
        .snapshot()
        .nodes
        .iter()
        .find(|node| node.id == "a")?
        .scripts
        .get("Game.Turret")?
        .get(name)?
        .as_integer()
}
fn edit(session: &mut EditorSession, value: &str) -> acacia_editor::session::EditorCommandResult {
    let snapshot = session.snapshot();
    let panel =
        InspectorPanel::from_snapshot(&snapshot, &AssetStructurePanel::from_snapshot(&snapshot));
    let stamp = &panel
        .rows
        .iter()
        .find(|row| row.script && row.field_key == "Count")
        .unwrap()
        .stamp;
    session.edit_inspector_field(stamp, InspectorFieldEdit::Value(value))
}

#[test]
fn rust_component_hooks_run_in_the_real_host_with_validation_fixes_bounds_and_atomic_undo() {
    crate::initialize_editor_registry();
    let fixture = Fixture::new();
    let source = include_str!("../rust_inspector_fixture.rs");
    std::fs::write(&fixture.source, source).unwrap();
    fixture.build();
    let mut state = acacia_editor::state::EditorState::default();
    state.set_project(
        "Turret",
        fixture.project.path().display().to_string(),
        "Loaded",
    );
    {
        let mut turret =
            ScriptBehaviorEntry::managed("Game.Turret", "Turret", 1, 0, ScriptDimension::General)
                .unwrap();
        turret.descriptor.fields = [("Count", 1), ("Doubled", 2)]
            .into_iter()
            .map(|(name, value)| {
                let mut field =
                    acacia_api_desc::FieldDescriptor::new(name, acacia_api_desc::FieldType::I32);
                field.default_value = Some(acacia_api_desc::DescriptorValue(value.into()));
                field
            })
            .collect();
        state.set_script_behavior_manifest(vec![turret], None);
        state.set_nodes(vec![Node::new("a", "A")]);
        state.select_node("a");
    }
    let services =
        crate::editor_services::fixture::services_for_session(EditorSession::from_state(state));
    fixture.install(&services);
    {
        let mut session = services.session().borrow_mut();
        assert!(
            session
                .attach_script_to_node("a", "Game.Turret")
                .is_success()
        );
        assert_eq!(count(&session, "Count"), Some(5));
        assert!(session.undo().is_success());
        assert_eq!(count(&session, "Count"), None);
        assert!(session.redo().is_success());
        assert_eq!(count(&session, "Count"), Some(5));
        assert!(!edit(&mut session, "-1").is_success());
        assert_eq!(count(&session, "Count"), Some(5));
        assert!(edit(&mut session, "50").is_success());
        assert_eq!(count(&session, "Count"), Some(10));
        assert_eq!(count(&session, "Doubled"), Some(20));
        let bounds = session.component_editor_frame_bounds("a").unwrap();
        assert_eq!(bounds.center, [0.0, 10.0, 0.0]);
        assert_eq!(bounds.extents, [1.0; 3]);
        assert!(session.undo().is_success());
        assert_eq!(count(&session, "Count"), Some(5));
        assert_eq!(count(&session, "Doubled"), Some(2));
        assert!(
            session
                .snapshot()
                .console_entries
                .iter()
                .any(|entry| entry.message.contains("negative count"))
        );
        assert!(
            session
                .component_editor_sections()
                .iter()
                .any(|section| section.component_type == TURRET)
        );
    }
    services.shutdown_with_host();
}
