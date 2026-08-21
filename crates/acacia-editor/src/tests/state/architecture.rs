#[test]
fn state_models_are_split_from_state_facade() {
    let state_src = include_str!("../../state.rs");
    let node_instances_src = include_str!("../../state/node_instances.rs");
    let node_placement_src = include_str!("../../state/node_placement.rs");
    let tool_src = include_str!("../../state/tool.rs");

    assert!(
        state_src.contains("pub use tool::EditorTool;"),
        "state facade must re-export the focused tool model"
    );
    assert!(
        !state_src.contains("pub enum EditorTool"),
        "state facade must not own editor tool variants"
    );
    assert!(
        tool_src.contains("pub enum EditorTool"),
        "tool module must own editor tool variants"
    );

    assert!(
        state_src.contains("pub use node_placement::NewNodeParent;"),
        "state facade must re-export node placement semantics"
    );
    assert!(
        !state_src.contains("pub enum NewNodeParent"),
        "state facade must not own node placement semantics"
    );
    assert!(
        node_placement_src.contains("pub enum NewNodeParent"),
        "node placement module must own create-parent semantics"
    );

    assert!(
        !state_src.contains("struct ExpansionMeta"),
        "state facade must not own node-instance expansion provenance"
    );
    assert!(
        node_instances_src.contains("pub(super) struct ExpansionMeta"),
        "node instance module must own expansion provenance"
    );
}

#[test]
fn command_history_execution_is_split_from_state_facade() {
    let state_src = include_str!("../../state.rs");
    let command_history_src = include_str!("../../state/command_history.rs");

    assert!(
        !state_src.contains("pub fn undo(&mut self)"),
        "state facade must not own undo execution"
    );
    assert!(
        command_history_src.contains("pub fn undo(&mut self)"),
        "command history module must own undo execution"
    );
    assert!(
        command_history_src.contains("pub(super) fn execute_command"),
        "command history module must own shared command execution"
    );
}

#[test]
fn command_snapshot_replay_is_split_from_state_facade() {
    let state_src = include_str!("../../state.rs");
    let command_snapshots_src = include_str!("../../state/command_snapshots.rs");

    assert!(
        !state_src.contains("fn current_world_state"),
        "state facade must not own world command snapshot capture"
    );
    assert!(
        command_snapshots_src.contains("fn current_world_state"),
        "command snapshot module must own world command snapshot capture"
    );
    assert!(
        !state_src.contains("fn apply_asset_state"),
        "state facade must not own asset command snapshot replay"
    );
    assert!(
        command_snapshots_src.contains("fn apply_asset_state"),
        "command snapshot module must own asset command snapshot replay"
    );
}

#[test]
fn console_mutation_is_split_from_state_facade() {
    let state_src = include_str!("../../state.rs");
    let console_src = include_str!("../../state/console.rs");

    for helper in [
        "clear_console",
        "push_console_entry",
        "report_error",
        "report_info",
        "report_warn",
    ] {
        assert!(
            !state_src.contains(&format!("pub fn {helper}(")),
            "state facade must not own console helper `{helper}`"
        );
        assert!(
            console_src.contains(&format!("pub fn {helper}(")),
            "console module must own console helper `{helper}`"
        );
    }
}

#[test]
fn world_document_naming_is_split_from_state_facade() {
    let state_src = include_str!("../../state.rs");
    let document_src = include_str!("../../state/document_state.rs");

    assert!(
        !state_src.contains("fn world_name_from_path"),
        "state facade must not own world document naming"
    );
    assert!(
        document_src.contains("fn world_name_from_path"),
        "document state module must own world document naming"
    );
}

#[test]
fn node_graph_helpers_are_split_from_state_facade() {
    let state_src = include_str!("../../state.rs");
    let node_graph_src = include_str!("../../state/node_graph_state.rs");

    assert!(
        !state_src.contains("fn check_dimension_edge"),
        "state facade must not own node dimension edge checks"
    );
    assert!(
        node_graph_src.contains("fn check_dimension_edge"),
        "node graph module must own node dimension edge checks"
    );
    assert!(
        !state_src.contains("fn next_duplicate_node_name"),
        "state facade must not own node naming helpers"
    );
    assert!(
        node_graph_src.contains("fn next_duplicate_node_name"),
        "node graph module must own node naming helpers"
    );
    assert!(
        node_graph_src.contains("fn frameable_node_id"),
        "node graph module must own frameable-node resolution"
    );
}

#[test]
fn selection_target_state_is_split_from_state_facade() {
    let state_src = include_str!("../../state.rs");
    let selection_src = include_str!("../../state/selection.rs");

    assert!(
        !state_src.contains("fn current_selection"),
        "state facade must not own current selection resolution"
    );
    assert!(
        selection_src.contains("fn current_selection"),
        "selection module must own current selection resolution"
    );
    assert!(
        !state_src.contains("fn apply_selection_state"),
        "state facade must not own selection replay"
    );
    assert!(
        selection_src.contains("fn apply_selection_state"),
        "selection module must own selection replay"
    );
    assert!(
        selection_src.contains("fn inspector_target"),
        "selection module must own inspector target resolution"
    );
}

#[test]
fn node_asset_commands_are_split_from_node_commands() {
    let node_commands_src = include_str!("../../state/node_commands.rs");
    let node_asset_commands_src = include_str!("../../state/node_asset_commands.rs");

    assert!(
        !node_commands_src.contains("fn instantiate_node_asset_internal"),
        "plain node command module must not own node-asset instancing internals"
    );
    assert!(
        node_asset_commands_src.contains("fn instantiate_node_asset_internal"),
        "node asset command module must own instancing internals"
    );
    assert!(
        node_asset_commands_src.contains("pub(super) fn resolve_node_asset_source"),
        "node asset command module must own node-asset source resolution"
    );
}

#[test]
fn node_hierarchy_commands_are_split_from_node_commands() {
    let node_commands_src = include_str!("../../state/node_commands.rs");
    let node_hierarchy_commands_src = include_str!("../../state/node_hierarchy_commands.rs");

    assert!(
        !node_commands_src.contains("pub fn move_node"),
        "plain node command module must not own hierarchy move commands"
    );
    assert!(
        node_hierarchy_commands_src.contains("pub fn move_node"),
        "hierarchy command module must own drag/drop move"
    );
    assert!(
        node_hierarchy_commands_src.contains("pub fn reparent_node"),
        "hierarchy command module must own explicit reparent"
    );
    assert!(
        node_hierarchy_commands_src.contains("pub fn reorder_node"),
        "hierarchy command module must own sibling reorder"
    );
}

#[test]
fn node_preset_commands_are_split_from_node_commands() {
    let node_commands_src = include_str!("../../state/node_commands.rs");
    let node_preset_commands_src = include_str!("../../state/node_preset_commands.rs");

    assert!(
        !node_commands_src.contains("pub fn create_node_with_preset("),
        "plain node command module must not own preset component seeding"
    );
    assert!(
        node_preset_commands_src.contains("pub fn create_node_with_preset("),
        "node preset command module must own preset creation"
    );
    assert!(
        node_preset_commands_src.contains("component_default_table"),
        "node preset command module must own descriptor default seeding"
    );
}

#[test]
fn node_delete_commands_are_split_from_node_commands() {
    let node_commands_src = include_str!("../../state/node_commands.rs");
    let node_delete_commands_src = include_str!("../../state/node_delete_commands.rs");

    assert!(
        !node_commands_src.contains("pub fn delete_nodes("),
        "plain node command module must not own node deletion batches"
    );
    assert!(
        node_delete_commands_src.contains("pub fn delete_selected_node("),
        "node delete command module must own selected-node deletion"
    );
    assert!(
        node_delete_commands_src.contains("pub fn delete_nodes("),
        "node delete command module must own batch deletion"
    );
}

#[test]
fn node_instance_overrides_are_split_from_expansion() {
    let node_instances_src = include_str!("../../state/node_instances.rs");
    let node_instance_overrides_src = include_str!("../../state/node_instance_overrides.rs");

    assert!(
        !node_instances_src.contains("pub(super) fn set_override_field("),
        "node instance expansion module must not own override delta mutation"
    );
    assert!(
        node_instance_overrides_src.contains("pub(super) fn set_override_field("),
        "node instance override module must own override field mutation"
    );
    assert!(
        node_instance_overrides_src
            .contains("pub(super) fn apply_node_asset_overrides_to_node_file("),
        "node instance override module must own override application to node_asset files"
    );
}

#[test]
fn node_transform_overrides_are_split_from_transform_commands() {
    let node_transforms_src = include_str!("../../state/node_transforms.rs");
    let node_transform_overrides_src = include_str!("../../state/node_transform_overrides.rs");

    assert!(
        !node_transforms_src.contains("fn transform_override_delta_for("),
        "node transform command module must not own instance override delta generation"
    );
    assert!(
        node_transform_overrides_src.contains("fn transform_override_delta_for("),
        "node transform override module must own transform override delta generation"
    );
    assert!(
        node_transform_overrides_src.contains("pub(super) fn apply_instance_transform_override("),
        "node transform override module must own transform override command application"
    );
}

#[test]
fn instance_override_commands_are_split_from_inspector_commands() {
    let inspector_commands_src = include_str!("../../state/inspector_commands.rs");
    let instance_override_commands_src = include_str!("../../state/instance_override_commands.rs");

    assert!(
        !inspector_commands_src.contains("fn apply_override_delta"),
        "inspector command module must not own node-asset override lifecycle"
    );
    assert!(
        instance_override_commands_src.contains("fn apply_override_delta"),
        "instance override command module must own override delta writes"
    );
    assert!(
        instance_override_commands_src.contains("pub fn applied_node_asset_file_for_instance"),
        "instance override command module must own apply-to-source preparation"
    );
    assert!(
        instance_override_commands_src.contains("pub fn unpack_node_instance"),
        "instance override command module must own unpacking node instances"
    );
}

#[test]
fn selected_node_inspector_flush_is_split_from_state_facade() {
    let state_src = include_str!("../../state.rs");
    let inspector_commands_src = include_str!("../../state/inspector_commands.rs");
    let node_inspector_commands_src = include_str!("../../state/node_inspector_commands.rs");

    assert!(
        !state_src.contains("pub fn flush_selected_node_inspector("),
        "state facade must not own selected-node inspector flushing"
    );
    assert!(
        !inspector_commands_src.contains("pub fn flush_selected_node_inspector("),
        "component inspector command module must not own selected-node inspector flushing"
    );
    assert!(
        node_inspector_commands_src.contains("pub fn flush_selected_node_inspector("),
        "node inspector command module must own selected-node inspector flushing"
    );
    assert!(
        node_inspector_commands_src.contains("pub fn set_node_transform_field("),
        "node inspector command module must own transform field writes"
    );
}

#[test]
fn component_inspector_rows_are_split_from_inspector_state() {
    let inspector_state_src = include_str!("../../state/inspector_state.rs");
    let component_inspector_src = include_str!("../../state/component_inspector_state.rs");

    assert!(
        !inspector_state_src.contains("fn component_inspector_fields"),
        "inspector state must not own component row construction"
    );
    assert!(
        component_inspector_src.contains("fn component_inspector_fields"),
        "component inspector module must own component row construction"
    );
    assert!(
        component_inspector_src.contains("raw_component_rows"),
        "component inspector module must own raw component fallback rows"
    );
}

#[test]
fn component_field_commands_are_split_from_component_lifecycle_commands() {
    let inspector_commands_src = include_str!("../../state/inspector_commands.rs");
    let component_field_commands_src = include_str!("../../state/component_field_commands.rs");

    assert!(
        !inspector_commands_src.contains("pub fn set_node_component_field("),
        "component lifecycle command module must not own component field writes"
    );
    assert!(
        component_field_commands_src.contains("pub fn set_node_component_field("),
        "component field command module must own component field writes"
    );
    assert!(
        component_field_commands_src.contains("pub fn mutate_node_component_array("),
        "component field command module must own component array mutation"
    );
}

#[test]
fn script_inspector_rows_are_split_from_inspector_state() {
    let inspector_state_src = include_str!("../../state/inspector_state.rs");
    let script_inspector_src = include_str!("../../state/script_inspector_state.rs");

    assert!(
        !inspector_state_src.contains("fn script_inspector_fields"),
        "inspector state must not own script row construction"
    );
    assert!(
        script_inspector_src.contains("fn script_inspector_fields"),
        "script inspector module must own script row construction"
    );
    assert!(
        script_inspector_src.contains("raw_script_field_rows"),
        "script inspector module must own raw script fallback rows"
    );
}

#[test]
fn script_field_commands_are_split_from_script_attach_commands() {
    let script_commands_src = include_str!("../../state/script_commands.rs");
    let script_field_commands_src = include_str!("../../state/script_field_commands.rs");

    assert!(
        !script_commands_src.contains("pub fn set_node_script_field("),
        "script attach command module must not own script field writes"
    );
    assert!(
        script_field_commands_src.contains("pub fn set_node_script_field("),
        "script field command module must own script field writes"
    );
    assert!(
        script_field_commands_src.contains("pub fn mutate_node_script_array("),
        "script field command module must own script array mutation"
    );
}

#[test]
fn settings_inspector_rows_are_split_from_inspector_state() {
    let inspector_state_src = include_str!("../../state/inspector_state.rs");
    let settings_inspector_src = include_str!("../../state/settings_inspector_state.rs");

    assert!(
        !inspector_state_src.contains("fn settings_inspector_fields"),
        "inspector state must not own project-settings row construction"
    );
    assert!(
        settings_inspector_src.contains("fn settings_inspector_fields"),
        "settings inspector module must own project-settings row construction"
    );
    assert!(
        settings_inspector_src.contains("read_settings_table"),
        "settings inspector module must own settings file value reads"
    );
}
