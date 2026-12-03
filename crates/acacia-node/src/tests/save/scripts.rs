//! Saving a managed script that is both live and pending: the live reader's
//! values win, and the authored table keeps what the live script cannot
//! express.

use acacia_binary::{Table, Value};
use acacia_ecs::Resource;
use acacia_script_fields::field_map::{DYNAMIC_TAG_I32, FieldEntry};

use super::*;

const SCRIPT: &str = "Game.Mover";
const SCRIPT_TYPE: u64 = 0x6d6f_7665_7200_0001;
const NODE: Uuid = Uuid::from_u128(0x6d6f_7665_7200_4000_8000_0000_0000_0001);

struct LiveFields(Table);
impl Resource for LiveFields {}

fn mover_entry() -> FieldBlobEntry {
    FieldBlobEntry {
        type_id: SCRIPT_TYPE,
        layout_fingerprint: 0,
        network_schema_id: 0,
        blob_size: 4,
        blob_alignment: 4,
        fields: vec![FieldEntry {
            type_tag: 0,
            replication: Default::default(),
            ecs_offset: 0,
            name: "Speed".to_string(),
            former_names: Vec::new(),
        }],
        dynamic_fields: vec![DynamicFieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            kind: DynamicFieldKind::Set,
            element_tag: DYNAMIC_TAG_AGGREGATE,
            key_tag: 0,
            value_tag: 0,
            name: "Waypoints".to_string(),
            element_layout: vec![AggregateLeaf {
                path: "Id".to_string(),
                tag: DYNAMIC_TAG_I32,
                former_names: Vec::new(),
            }],
            key_layout: Vec::new(),
            value_layout: Vec::new(),
        }],
        default_blob: vec![0; 4],
        dynamic_defaults: Vec::new(),
    }
}

fn waypoint(id: i64, note: Option<&str>) -> Value {
    let mut table = Table::new();
    table.insert("Id".to_string(), Value::Integer(id));
    if let Some(note) = note {
        table.insert("Note".to_string(), Value::String(note.to_string()));
    }
    Value::Table(table)
}

/// The table `collect_script_tables` saves for `SCRIPT` when the live reader
/// reports `live` and the entity still holds `authored` as pending fields.
fn saved_script(live: Table, authored: &Table) -> Table {
    let mut world = World::new();
    PendingScriptFields::register(&mut world);
    let mut field_map = FieldMapResource::from_entries(vec![mover_entry()]);
    field_map.register_name(SCRIPT.to_string(), SCRIPT_TYPE);
    world.insert_resource(field_map);
    world.insert_resource(LiveFields(live));
    world.insert_resource(ManagedScriptFieldReaders {
        collect: |world, _| {
            let live = world.resource::<LiveFields>().0.clone();
            Ok([(SCRIPT.to_string(), Value::Table(live))].into_iter().collect())
        },
        collect_dynamic: |_, _, _, _| Ok(()),
    });
    let entity = world.spawn();
    let mut pending = PendingScriptFields::default();
    pending.insert_authored_fields(
        SCRIPT.to_string(),
        acacia_binary::binary_value::encode_table(authored).unwrap(),
    );
    world.add_component(entity, pending);

    let scripts = collect_script_tables(&world, entity, NODE).unwrap();
    scripts.get(SCRIPT).and_then(Value::as_table).unwrap().clone()
}

#[test]
fn a_live_script_keeps_its_values_and_the_authored_keys_it_does_not_declare() {
    let mut live = Table::new();
    live.insert("Speed".to_string(), Value::Float(1.0));
    let mut authored = Table::new();
    authored.insert("Speed".to_string(), Value::Float(2.0));
    authored.insert("Waypoints".to_string(), Value::Array(vec![waypoint(1, None)]));
    authored.insert("Retired".to_string(), Value::String("kept".to_string()));

    let saved = saved_script(live, &authored);

    assert_eq!(saved.get("Speed"), Some(&Value::Float(1.0)));
    assert_eq!(saved.get("Retired"), Some(&Value::String("kept".to_string())));
    assert!(
        !saved.contains_key("Waypoints"),
        "a declared field the live script leaves out is not restored from the authored table"
    );
}

#[test]
fn a_set_item_keeps_the_unknown_keys_of_the_authored_item_with_its_identity() {
    let mut live = Table::new();
    live.insert("Speed".to_string(), Value::Float(1.0));
    live.insert(
        "Waypoints".to_string(),
        Value::Array(vec![waypoint(2, None), waypoint(1, None)]),
    );
    let mut authored = Table::new();
    authored.insert(
        "Waypoints".to_string(),
        Value::Array(vec![waypoint(1, Some("first")), waypoint(2, Some("second"))]),
    );

    let saved = saved_script(live, &authored);

    assert_eq!(
        saved.get("Waypoints"),
        Some(&Value::Array(vec![
            waypoint(2, Some("second")),
            waypoint(1, Some("first"))
        ]))
    );
}
