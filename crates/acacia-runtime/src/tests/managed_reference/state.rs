use super::*;

#[cfg(not(target_arch = "wasm32"))]
fn managed_reference_node_file(
    field_map: &acacia_script_fields::field_map::FieldMapResource,
) -> acacia_node::file::NodeFile {
    use std::collections::BTreeMap;

    const SCRIPT_NAME: &str = "ScriptTestAssembly.ReferenceLifecycleScript";
    const REFERENCE_NAME: &str = "ScriptTestAssembly.LifecycleReference";

    let reference = field_map
        .reference_type_by_name(REFERENCE_NAME)
        .expect("LifecycleReference metadata");
    let layout = &reference.field_blob;
    let make_reference = |value: i64, next: i64, shared: i64| {
        let mut fixed = layout.default_blob.clone();
        let mut authored = acacia_binary::Table::new();
        authored.insert("Value".to_string(), acacia_binary::Value::Integer(value));
        authored.insert("Next".to_string(), acacia_binary::Value::Integer(next));
        authored.insert("Shared".to_string(), acacia_binary::Value::Integer(shared));
        acacia_script_fields::field_map::try_apply_value_table_to_blob(&authored, &layout.fields, &mut fixed)
            .expect("encode LifecycleReference payload");
        let dynamic = layout
            .dynamic_defaults
            .iter()
            .map(|field| (field.name.clone(), field.bytes.clone()))
            .collect::<BTreeMap<_, _>>();
        acacia_node::file::SerializedReferenceEntry::new(layout.type_id, fixed, dynamic)
            .expect("valid LifecycleReference payload")
    };

    let mut refs = acacia_node::file::SerializedReferenceTable::new();
    refs.insert(1, make_reference(11, 2, 2))
        .expect("insert root lifecycle reference");
    refs.insert(2, make_reference(22, 1, 1))
        .expect("insert shared lifecycle reference");

    let mut script_fields = acacia_binary::Table::new();
    script_fields.insert("Root".to_string(), acacia_binary::Value::Integer(1));
    let mut scripts = acacia_binary::Table::new();
    scripts.insert(SCRIPT_NAME.to_string(), acacia_binary::Value::Table(script_fields));

    acacia_node::file::NodeFile {
        header: acacia_node::file::NodeHeader {
            id: uuid::Uuid::new_v4(),
            name: "managed-reference-lifecycle".to_string(),
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: acacia_node::file::NodeSettings::default(),
        },
        nodes: vec![acacia_node::file::NodeData {
            id: uuid::Uuid::new_v4(),
            name: "ReferenceLifecycle".into(),
            order: 0,
            parent: None,
            dimension: Some("general".into()),
            transform_3d: None,
            transform_2d: None,
            components: acacia_binary::Table::new(),
            scripts,
            refs,
            instance: None,
            overrides: None,
        }],
    }
}

#[cfg(not(target_arch = "wasm32"))]
type ManagedReferenceEntrySnapshot = (
    u64,
    u64,
    u64,
    Vec<u8>,
    std::collections::BTreeMap<String, Vec<u8>>,
    Vec<u64>,
);

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Debug, Eq, PartialEq)]
struct ManagedReferenceTableSnapshot {
    owner: u64,
    entries: Vec<ManagedReferenceEntrySnapshot>,
}

#[cfg(not(target_arch = "wasm32"))]
fn managed_reference_table_snapshot(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
) -> ManagedReferenceTableSnapshot {
    let table = world
        .get_component::<acacia_script_fields::ScriptReferenceTable>(entity)
        .expect("entity must carry a script reference table");
    let entries = table
        .iter()
        .map(|(id, entry)| {
            (
                id.value(),
                entry.concrete_type_id(),
                entry.layout_id().value(),
                entry.fixed().to_vec(),
                entry.dynamic().clone(),
                entry.links().iter().map(|link| link.target().value()).collect(),
            )
        })
        .collect();
    ManagedReferenceTableSnapshot {
        owner: table.owner().value(),
        entries,
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn managed_reference_handles(world: &acacia_ecs::World, entity: acacia_core::Entity) -> Vec<u64> {
    world
        .get_component::<acacia_script_fields::ScriptReferenceTable>(entity)
        .expect("entity must carry a script reference table")
        .iter()
        .map(|(_, entry)| entry.gc_handle().0)
        .collect()
}

#[cfg(not(target_arch = "wasm32"))]
fn managed_reference_value(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
    reference_id: u64,
    layout: &acacia_script_fields::field_map::FieldBlobEntry,
) -> i32 {
    let field = layout
        .fields
        .iter()
        .find(|field| field.name == "Value")
        .expect("LifecycleReference.Value metadata");
    let offset = usize::from(field.ecs_offset);
    let id = acacia_script_fields::ReferenceId::new(reference_id).expect("valid reference ID");
    let references = world
        .get_component::<acacia_script_fields::ScriptReferenceTable>(entity)
        .expect("entity must carry a script reference table");
    let fixed = references.get(id).expect("reference entry must exist").fixed();
    i32::from_le_bytes(fixed[offset..offset + 4].try_into().unwrap())
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct ManagedReferenceScriptState {
    root: u64,
    observation: i32,
    awake_count: i32,
    generation: u64,
    gc_handle: u64,
}

#[cfg(not(target_arch = "wasm32"))]
fn managed_reference_script_state(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
    layout: &acacia_script_fields::field_map::FieldBlobEntry,
) -> ManagedReferenceScriptState {
    let type_id = acacia_scripting_core::ScriptTypeId::from_raw_unchecked(layout.type_id);
    let store = world.resource::<acacia_scripting_core::ManagedScriptStore>();
    let entry = store
        .get(entity, type_id)
        .expect("ReferenceLifecycleScript managed storage");
    let fixed = entry.fixed_fields();
    assert_eq!(fixed.len(), usize::try_from(layout.blob_size).unwrap());

    let offset = |name: &str| {
        usize::from(
            layout
                .fields
                .iter()
                .find(|field| field.name == name)
                .unwrap_or_else(|| panic!("missing {name} field metadata"))
                .ecs_offset,
        )
    };
    let root = offset("Root");
    let observation = offset("Observation");
    let awake_count = offset("AwakeCount");
    let generation = offset("ReferenceGeneration");
    ManagedReferenceScriptState {
        root: u64::from_le_bytes(fixed[root..root + 8].try_into().unwrap()),
        observation: i32::from_le_bytes(fixed[observation..observation + 4].try_into().unwrap()),
        awake_count: i32::from_le_bytes(fixed[awake_count..awake_count + 4].try_into().unwrap()),
        generation: u64::from_le_bytes(fixed[generation..generation + 8].try_into().unwrap()),
        gc_handle: entry.slot().gc_handle,
    }
}

mod fields;
mod foreign;
mod generic;
mod lifecycle;
#[cfg(not(target_arch = "wasm32"))]
mod reload_changed_fields;
#[cfg(not(target_arch = "wasm32"))]
mod reload_edits;
#[cfg(not(target_arch = "wasm32"))]
mod reload_removed_types;
#[cfg(not(target_arch = "wasm32"))]
mod waiting_scripts;
mod woven_collections;
