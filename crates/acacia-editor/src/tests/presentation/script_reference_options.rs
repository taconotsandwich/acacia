use super::*;
use crate::presentation::{asset_structure::AssetStructurePanel, inspector::InspectorPanel};
use crate::state::{EditorState, ScriptDimension};
use acacia_api_desc::{DescriptorKey, DescriptorRef, FieldDescriptor, FieldType};

fn check_script_reference_picker(owner: &str, target: &str, target_key: &str, native: bool) {
    let mut owner_behavior =
        ScriptBehaviorEntry::managed(owner, "Owner", 1, 0, ScriptDimension::General).unwrap();
    if native {
        owner_behavior.descriptor.key =
            DescriptorKey::new(format!("script://Rust/{owner}")).unwrap();
    }
    owner_behavior.descriptor.fields = vec![FieldDescriptor::new(
        "target",
        FieldType::ComponentRef {
            component_type: DescriptorRef::new(DescriptorKey::new(target_key).unwrap()),
        },
    )];
    let mut target_behavior =
        ScriptBehaviorEntry::managed(target, "Target", 2, 0, ScriptDimension::General).unwrap();
    target_behavior.descriptor.key = DescriptorKey::new(target_key).unwrap();
    let mut state = EditorState::default();
    let behaviors = vec![owner_behavior, target_behavior];
    if native {
        state.set_native_script_behaviors(behaviors);
    } else {
        state.set_script_behavior_manifest(behaviors, None);
    }
    state.set_nodes(vec![
        node("owner", "Owner", None, 0),
        node_with_scripts("match", "Target root", None, 1, &[target]),
        node_with_scripts("child", "Target child", Some("match"), 0, &[target]),
        node_with_scripts("other", "Other script", None, 2, &["other::Target"]),
        node("empty", "Empty", None, 3),
    ]);
    state.attach_script_to_node("owner", owner).unwrap();
    state.select_node("owner");
    let snapshot = state.snapshot();
    let panel =
        InspectorPanel::from_snapshot(&snapshot, &AssetStructurePanel::from_snapshot(&snapshot));
    let row = panel
        .rows
        .iter()
        .find(|row| row.script && row.component == owner && row.field_key == "target")
        .unwrap();
    assert_eq!(row.editor_kind, "node");
    assert_eq!(row.asset_type, target_key);
    let mut picker = ReferencePicker::default();
    picker.open(&row.editor_kind, &row.asset_type);
    let options = |picker: &ReferencePicker| {
        reference_options(
            &snapshot,
            &picker.kind,
            &picker.asset_kind,
            &picker.tree.filter,
            &picker.tree.collapsed,
        )
    };
    assert_eq!(
        ref_option_tree(&options(&picker)),
        [
            ("None".to_string(), String::new(), 0, false),
            ("Target root".to_string(), "match".to_string(), 0, false),
            ("Target child".to_string(), "child".to_string(), 1, false),
        ]
    );
    picker.tree.filter = "CHILD".to_string();
    assert_eq!(
        ref_option_tree(&options(&picker)),
        [
            ("None".to_string(), String::new(), 0, false),
            ("Target child".to_string(), "child".to_string(), 0, false),
        ]
    );
}

#[test]
fn rust_script_reference_picker_lists_nodes_with_the_filtered_script() {
    check_script_reference_picker(
        "game::Owner",
        "game::Target",
        "script://Rust/game::Target",
        true,
    );
}

#[test]
fn managed_script_reference_picker_lists_nodes_with_the_filtered_script() {
    check_script_reference_picker(
        "Game.Owner",
        "Game.Target",
        "script://GameAssembly/Game.Target",
        false,
    );
}
