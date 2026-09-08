use super::*;

#[test]
fn value_dependencies_precede_containers_and_pointer_cycles_compile() {
    let model = ApiModel::load_str(
        r#"
[[types]]
name = "Outer"
kind = "struct"
fields = [{ name = "items", type = "[Inner; 2]" }]
[[types]]
name = "Inner"
kind = "struct"
fields = [{ name = "point", type = "Point" }, { name = "state", type = "State" }]
[[types]]
name = "Point"
kind = "struct"
fields = [{ name = "x", type = "f32" }, { name = "y", type = "f32" }]
[[types]]
name = "State"
kind = "enum"
repr = "u8"
variants = ["Ready", "Done"]
[[types]]
name = "Node"
kind = "struct"
fields = [{ name = "next", type = "*mut Node" }, { name = "owner", type = "*const Owner" }]
[[types]]
name = "Owner"
kind = "struct"
fields = [{ name = "head", type = "*mut Node" }]
[[types]]
name = "f32"
kind = "primitive"
[[types]]
name = "u8"
kind = "primitive"
[[functions]]
name = "acacia_node"
returns = "Node"
params = [{ name = "input", type = "*const Node" }]
"#,
    )
    .unwrap();
    super::arrays::compile_c(&format!(
        "{}\n{}",
        emit_c_header(&model),
        r#"
_Static_assert(sizeof(acacia_outer) == 24, "transitive value and array layout");
_Static_assert(offsetof(acacia_inner, state) == 8, "enum value dependency");
_Static_assert(sizeof(acacia_node_t) == 2 * sizeof(void *), "recursive pointers");
float read_nested_value(const acacia_outer *value) {
    return value->items[1].point.y;
}
acacia_node_t *read_pointer_cycle(acacia_node_t *node) {
    return node->owner->head->next;
}
acacia_node_t call_export_with_matching_type_name(const acacia_node_t *node) {
    return acacia_node(node);
}
"#
    ));
}

#[test]
#[should_panic(expected = "cyclic C value dependencies: Outer, Inner")]
fn impossible_value_cycles_report_the_involved_types() {
    let model = ApiModel::load_str(
        r#"
[[types]]
name = "Outer"
kind = "struct"
fields = [{ name = "inner", type = "Inner" }]
[[types]]
name = "Inner"
kind = "struct"
fields = [{ name = "outer", type = "Outer" }]
"#,
    )
    .unwrap();
    emit_c_header(&model);
}
