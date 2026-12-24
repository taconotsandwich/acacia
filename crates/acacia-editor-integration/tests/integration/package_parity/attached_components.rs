//! What the editor stores for a component it adds, for the components of every
//! package. A field that declares no default is one its component leaves unset,
//! as a body leaves its mass override: any value stored for it is a choice
//! nobody made.

use acacia_api_desc::{ComponentDimension, FieldDescriptor, FieldType};
use acacia_binary::{Table, Value};
use acacia_editor::state::{EditorState, NodeDimension};

/// Each way `table`, stored for a value whose fields are `fields`, differs from
/// the defaults those fields declare.
fn faults(owner: &str, fields: &[FieldDescriptor], table: &Table, found: &mut Vec<String>) {
    for field in fields {
        let path = format!("{owner}.{}", field.name);
        let declared = field.visibility.serializable && field.default_value.is_some();
        match table.get(&field.name) {
            Some(value) if !declared => found.push(format!("{path} declares no default and is stored as {value:?}")),
            None if declared => found.push(format!("{path} declares a default and is not stored")),
            Some(Value::Table(nested)) => {
                if let FieldType::Table { fields } = &field.ty {
                    faults(&path, fields, nested, found);
                }
            }
            _ => {}
        }
    }
}

#[test]
fn an_added_component_stores_the_defaults_it_declares_and_nothing_else() {
    crate::initialize_editor_registry();
    let manifest = acacia_editor_manifest::build_builtin_manifest().unwrap();
    let mut state = EditorState::default();
    state.set_component_manifest(manifest.clone());

    let mut found = Vec::new();
    for descriptor in &manifest.components {
        let dimension = match descriptor.dimension {
            ComponentDimension::Any => NodeDimension::General,
            ComponentDimension::Requires2D => NodeDimension::D2,
            ComponentDimension::Requires3D => NodeDimension::D3,
        };
        state.new_world_with_root("assets/worlds/added.acacia", dimension);
        let root = state.to_node_file().unwrap().nodes[0].id.to_string();
        for reset in [false, true] {
            let stored = if reset {
                state.reset_component_on_node(&root, &descriptor.name)
            } else {
                state.attach_component_to_node(&root, &descriptor.name)
            };
            stored.unwrap_or_else(|error| panic!("{}: {error}", descriptor.name));
            let node = state.to_node_file().unwrap().nodes.remove(0);
            for (name, table) in &node.components {
                let held = manifest
                    .components
                    .iter()
                    .find(|component| component.name == *name)
                    .unwrap();
                faults(name, &held.fields, table.as_table().unwrap(), &mut found);
            }
        }
    }

    found.sort();
    found.dedup();
    assert!(
        found.is_empty(),
        "components the editor does not add at their defaults:\n{}",
        found.join("\n")
    );
}
