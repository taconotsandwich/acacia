//! `OptionalEntityRefField`, `with_optional_entity_ref`,
//! `with_entity_ref_list` and `with_entity_ref_rows`: authored node ids that
//! resolve to live entities when the component loads.

use acacia_core::engine::EntityBits;
use alloc::sync::Arc;

use acacia_binary::{Table, Value};
use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::World;

use super::{OptionalEntityRefField, with_entity_ref_list, with_entity_ref_rows, with_optional_entity_ref};
use crate::load::components::load_node_with_resolver;
use crate::node_component::DescriptorFieldGroup;
use crate::registry::{DefaultFn, DeserializeFn, NodeComponentDescriptor, NodeComponentRegistry, SerializeFn};
use crate::{NodeFile, NodeInstanceResolver};

const TARGET_ID: uuid::Uuid = uuid::Uuid::from_u128(0x0f1e_2d3c_4b5a_4978_8695_a4b3_c2d1_e0f1);
const SECOND_ID: uuid::Uuid = uuid::Uuid::from_u128(0x1a2b_3c4d_5e6f_4a7b_8c9d_0e1f_2a3b_4c5d);

#[derive(Debug, Clone, PartialEq, crate::NodeComponent, acacia_ecs::Component)]
#[node_component(key = "acacia.test.AnchorProbe", name = "AnchorProbe", category = Core)]
struct AnchorProbe {
    #[node_component(rename = "Anchor", group = OptionalEntityRefField)]
    #[entities]
    anchor: Option<Entity>,
}

fn anchored_registration() -> NodeComponentDescriptor {
    with_optional_entity_ref::<AnchorProbe>(
        AnchorProbe::node_component_registration(),
        "Anchor",
        |probe| probe.anchor,
        |probe, anchor| probe.anchor = anchor,
    )
}

fn anchor_table(anchor: Value) -> Table {
    let mut table = Table::new();
    table.insert("Anchor".to_string(), anchor);
    table
}

fn decode(anchor: Option<Value>) -> Result<Option<Entity>, crate::error::NodeError> {
    let table = anchor.map(anchor_table).unwrap_or_default();
    OptionalEntityRefField::decode_group("AnchorProbe", "Anchor", &table)
}

#[test]
fn an_authored_node_id_must_be_a_uuid_string() {
    let error = decode(Some(Value::Integer(7))).unwrap_err();
    assert_eq!(
        error.to_string(),
        "component deserialization error: AnchorProbe: field 'Anchor' must be a node id string"
    );

    let error = decode(Some(Value::String("not-a-node".to_string()))).unwrap_err();
    assert!(
        error
            .to_string()
            .starts_with("component deserialization error: AnchorProbe: field 'Anchor' has invalid UUID: "),
        "{error}"
    );
}

#[test]
fn an_absent_blank_or_nil_node_id_decodes_as_unassigned() {
    for anchor in [
        None,
        Some(Value::String(String::new())),
        Some(Value::String("  ".to_string())),
        Some(Value::String(uuid::Uuid::nil().to_string())),
        Some(Value::String(TARGET_ID.to_string())),
    ] {
        assert_eq!(decode(anchor).unwrap(), None);
    }
}

#[test]
fn loading_resolves_an_authored_node_id_to_its_live_entity() {
    let mut world = World::new();
    world.register_component::<AnchorProbe>("AnchorProbe");
    let target = world.spawn();
    world.assign_specific_id(target, TARGET_ID);
    let holder = world.spawn();

    let registration = anchored_registration();
    let authored = Value::Table(anchor_table(Value::String(TARGET_ID.hyphenated().to_string())));
    (registration.deserialize_fn)(&mut world, holder, &authored).unwrap();

    assert_eq!(world.get_component::<AnchorProbe>(holder).unwrap().anchor, Some(target));
}

#[test]
fn loading_fails_when_the_node_id_names_no_live_node() {
    let mut world = World::new();
    world.register_component::<AnchorProbe>("AnchorProbe");
    let holder = world.spawn();

    let registration = anchored_registration();
    let authored = Value::Table(anchor_table(Value::String(TARGET_ID.to_string())));
    let error = (registration.deserialize_fn)(&mut world, holder, &authored).unwrap_err();

    assert_eq!(
        error.to_string(),
        "component deserialization error: AnchorProbe: field 'Anchor' does not resolve to a node"
    );
    assert!(world.get_component::<AnchorProbe>(holder).is_none());
}

const HOLDER_ID: uuid::Uuid = uuid::Uuid::from_u128(0x0f1e_2d3c_4b5a_4978_8695_a4b3_c2d1_e0f2);

fn anchored_world() -> (World, NodeComponentRegistry) {
    let mut world = World::new();
    crate::register_node_runtime_components(&mut world);
    world.register_component::<AnchorProbe>("AnchorProbe");
    let mut registry = NodeComponentRegistry::new();
    registry.register_custom(anchored_registration());
    (world, registry)
}

/// A holder whose component names its child as its anchor.
fn anchored_file(anchor: uuid::Uuid) -> NodeFile {
    crate::parse_node_file(&format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Anchored"
format_version = {format}

[[node]]
id = "{HOLDER_ID}"
name = "Holder"
dimension = "general"

[node.components.AnchorProbe]
Anchor = "{anchor}"

[[node]]
id = "{TARGET_ID}"
name = "Target"
dimension = "general"
parent = "{HOLDER_ID}"
"#,
        format = crate::NODE_FILE_FORMAT,
    ))
    .unwrap()
}

fn canonical(file: &NodeFile, registry: &NodeComponentRegistry) -> NodeFile {
    let (file, issues) = crate::canonicalize_node_components(file, registry);
    assert_eq!(issues, Vec::<String>::new());
    file
}

#[test]
fn every_spawned_copy_of_a_file_refers_to_its_own_nodes() {
    let (mut world, registry) = anchored_world();
    let authored = anchored_file(TARGET_ID);
    for file in [canonical(&authored, &registry), authored] {
        for _ in 0..2 {
            let spawned =
                crate::instantiate_node_file_with_sources(&mut world, &registry, &file, Default::default()).unwrap();
            let holder = spawned.source_entities[&HOLDER_ID];
            assert_eq!(
                world.get_component::<AnchorProbe>(holder).unwrap().anchor,
                Some(spawned.source_entities[&TARGET_ID]),
            );
        }
    }
}

#[test]
fn a_spawned_copy_keeps_a_reference_to_a_node_outside_its_file() {
    let (mut world, registry) = anchored_world();
    let outside = world.spawn();
    let outside_id = world.assign_id(outside);

    let file = anchored_file(outside_id);
    let spawned = crate::instantiate_node_file_with_sources(&mut world, &registry, &file, Default::default()).unwrap();

    let holder = spawned.source_entities[&HOLDER_ID];
    assert_eq!(
        world.get_component::<AnchorProbe>(holder).unwrap().anchor,
        Some(outside)
    );
}

struct OneSource(NodeFile);

impl NodeInstanceResolver for OneSource {
    fn resolve(&mut self, _source_path: &str) -> Result<NodeFile, crate::NodeError> {
        Ok(self.0.clone())
    }
}

const PLACED: [uuid::Uuid; 2] = [uuid::Uuid::from_u128(0xA1), uuid::Uuid::from_u128(0xA2)];

/// A scene that places one source file twice, as `PLACED`.
fn scene_placing_twice() -> String {
    format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000002"
name = "Scene"
format_version = {format}

[[node]]
id = "{first}"
name = "First"
dimension = "general"
instance = "source.acacia"

[[node]]
id = "{second}"
name = "Second"
dimension = "general"
instance = "source.acacia"
"#,
        format = crate::NODE_FILE_FORMAT,
        first = PLACED[0],
        second = PLACED[1],
    )
}

#[test]
fn every_placed_instance_refers_to_its_own_nodes() {
    let scene = scene_placing_twice();
    let (_, registry) = anchored_world();
    let authored = anchored_file(TARGET_ID);
    for source in [canonical(&authored, &registry), authored] {
        let (mut world, registry) = anchored_world();
        load_node_with_resolver(&mut world, &registry, &scene, &mut OneSource(source)).unwrap();
        for instance in PLACED {
            let holder = world.lookup_by_id(instance).unwrap();
            let target = world
                .lookup_by_id(crate::remap_descendant_id(instance, TARGET_ID))
                .unwrap();
            assert_eq!(world.get_component::<AnchorProbe>(holder).unwrap().anchor, Some(target));
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, acacia_ecs::Component)]
struct ListProbe {
    #[entities]
    targets: Vec<Entity>,
}

/// A registration whose own codec carries no list, so every listed id the
/// tests see comes from `with_entity_ref_list`.
fn listed_registration() -> NodeComponentDescriptor {
    let deserialize: DeserializeFn = Arc::new(|world, entity, _value| {
        world.add_component(entity, ListProbe::default());
        Ok(())
    });
    let serialize: SerializeFn = Arc::new(|world, entity| {
        let probe = world.get_component::<ListProbe>(entity);
        Ok(probe.map(|_| Value::Table(Table::new())))
    });
    let default: DefaultFn = Arc::new(|| Ok(Value::Table(Table::new())));
    let type_id = ComponentTypeId::of::<ListProbe>();
    let registration = NodeComponentDescriptor::new("ListProbe", type_id, deserialize, Vec::new())
        .with_authoring(serialize, Some(default));
    with_entity_ref_list::<ListProbe>(
        registration,
        "Targets",
        |probe| probe.targets.as_slice(),
        |probe, targets| probe.targets = targets,
    )
}

fn list_world() -> (World, Entity, Entity) {
    let mut world = World::new();
    world.register_component::<ListProbe>("ListProbe");
    let first = world.spawn();
    world.assign_specific_id(first, TARGET_ID);
    let second = world.spawn();
    world.assign_specific_id(second, SECOND_ID);
    (world, first, second)
}

fn targets_table(targets: Value) -> Value {
    let mut table = Table::new();
    table.insert("Targets".to_string(), targets);
    Value::Table(table)
}

fn authored_list(ids: &[String]) -> Value {
    targets_table(Value::Array(ids.iter().cloned().map(Value::String).collect()))
}

fn load_list(world: &mut World, authored: &Value) -> Result<Entity, crate::error::NodeError> {
    let holder = world.spawn();
    let registration = listed_registration();
    (registration.deserialize_fn)(world, holder, authored)?;
    Ok(holder)
}

fn save_list(world: &mut World, targets: Vec<Entity>) -> Value {
    let holder = world.spawn();
    world.add_component(holder, ListProbe { targets });
    let serialize = listed_registration().serialize_fn.unwrap();
    serialize(world, holder).unwrap().unwrap()
}

fn listed(world: &World, holder: Entity) -> Vec<Entity> {
    world.get_component::<ListProbe>(holder).unwrap().targets.clone()
}

#[test]
fn saving_a_list_writes_each_listed_node_id_in_list_order() {
    let (mut world, first, second) = list_world();
    let unsaved = world.spawn();

    let saved = save_list(&mut world, vec![second, unsaved, first]);

    let expected = [SECOND_ID, TARGET_ID].map(|id| id.hyphenated().to_string());
    assert_eq!(saved, authored_list(&expected));
}

#[test]
fn loading_a_list_resolves_each_node_id_in_authored_order() {
    let (mut world, first, second) = list_world();
    let ids = [
        SECOND_ID.to_string(),
        String::new(),
        uuid::Uuid::nil().to_string(),
        TARGET_ID.to_string(),
    ];

    let holder = load_list(&mut world, &authored_list(&ids)).unwrap();

    assert_eq!(listed(&world, holder), vec![second, first]);
}

#[test]
fn a_saved_list_loads_back_to_the_same_entities() {
    let (mut world, first, second) = list_world();
    let saved = save_list(&mut world, vec![first, second]);

    let loaded = load_list(&mut world, &saved).unwrap();

    assert_eq!(listed(&world, loaded), vec![first, second]);
}

#[test]
fn an_empty_or_absent_list_loads_as_no_references() {
    let (mut world, _, _) = list_world();

    let empty = load_list(&mut world, &authored_list(&[])).unwrap();
    let absent = load_list(&mut world, &Value::Table(Table::new())).unwrap();

    assert_eq!(listed(&world, empty), Vec::<Entity>::new());
    assert_eq!(listed(&world, absent), Vec::<Entity>::new());
}

#[test]
fn an_empty_list_saves_as_an_empty_array() {
    let (mut world, _, _) = list_world();

    let saved = save_list(&mut world, Vec::new());

    assert_eq!(saved, targets_table(Value::Array(Vec::new())));
}

#[test]
fn the_default_value_holds_an_empty_list() {
    let default = listed_registration().default_fn.unwrap();

    assert_eq!(default().unwrap(), targets_table(Value::Array(Vec::new())));
}

#[test]
fn a_repeated_node_id_stays_repeated() {
    let (mut world, first, _) = list_world();
    let ids = [TARGET_ID.to_string(), TARGET_ID.to_string()];

    let holder = load_list(&mut world, &authored_list(&ids)).unwrap();

    assert_eq!(listed(&world, holder), vec![first, first]);
}

#[test]
fn loading_a_list_fails_when_one_node_id_names_no_live_node() {
    let mut world = World::new();
    world.register_component::<ListProbe>("ListProbe");
    let first = world.spawn();
    world.assign_specific_id(first, TARGET_ID);
    let holder = world.spawn();
    let authored = authored_list(&[TARGET_ID.to_string(), SECOND_ID.to_string()]);

    let registration = listed_registration();
    let error = (registration.deserialize_fn)(&mut world, holder, &authored).unwrap_err();

    assert_eq!(
        error.to_string(),
        "component deserialization error: ListProbe: field 'Targets' does not resolve to a node"
    );
    assert!(world.get_component::<ListProbe>(holder).is_none());
}

#[test]
fn a_list_must_hold_uuid_strings() {
    let (mut world, _, _) = list_world();

    for authored in [
        targets_table(Value::Array(vec![Value::Integer(7)])),
        targets_table(Value::String(TARGET_ID.to_string())),
    ] {
        let error = load_list(&mut world, &authored).unwrap_err();
        assert_eq!(
            error.to_string(),
            "component deserialization error: ListProbe: field 'Targets' must be an array of node id strings"
        );
    }

    let error = load_list(&mut world, &authored_list(&["not-a-node".to_string()])).unwrap_err();
    assert!(
        error
            .to_string()
            .starts_with("component deserialization error: ListProbe: field 'Targets' has invalid UUID: "),
        "{error}"
    );
}

/// `listed_registration` with `Targets` declared as a list of node references,
/// the way a component's descriptor declares one, which is what spawning and
/// instancing read to find the ids to remap.
fn declared_list_registration() -> NodeComponentDescriptor {
    let mut registration = listed_registration();
    registration
        .component_descriptor
        .fields
        .push(acacia_api_desc::FieldDescriptor::new(
            "Targets",
            acacia_api_desc::FieldType::Array {
                element: Box::new(acacia_api_desc::FieldType::EntityRef),
            },
        ));
    registration
}

fn declared_list_world() -> (World, NodeComponentRegistry) {
    let mut world = World::new();
    crate::register_node_runtime_components(&mut world);
    world.register_component::<ListProbe>("ListProbe");
    let mut registry = NodeComponentRegistry::new();
    registry.register_custom(declared_list_registration());
    (world, registry)
}

/// A holder whose list names its own child and then `outside`.
fn listing_file(outside: uuid::Uuid) -> NodeFile {
    crate::parse_node_file(&format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000003"
name = "Listing"
format_version = {format}

[[node]]
id = "{HOLDER_ID}"
name = "Holder"
dimension = "general"

[node.components.ListProbe]
Targets = ["{TARGET_ID}", "{outside}"]

[[node]]
id = "{TARGET_ID}"
name = "Target"
dimension = "general"
parent = "{HOLDER_ID}"
"#,
        format = crate::NODE_FILE_FORMAT,
    ))
    .unwrap()
}

#[test]
fn every_spawned_copy_of_a_file_lists_its_own_nodes_and_keeps_outside_ones() {
    let (mut world, registry) = declared_list_world();
    let outside = world.spawn();
    let outside_id = world.assign_id(outside);
    let authored = listing_file(outside_id);
    for file in [canonical(&authored, &registry), authored] {
        for _ in 0..2 {
            let spawned =
                crate::instantiate_node_file_with_sources(&mut world, &registry, &file, Default::default()).unwrap();
            let holder = spawned.source_entities[&HOLDER_ID];
            assert_eq!(
                listed(&world, holder),
                vec![spawned.source_entities[&TARGET_ID], outside]
            );
        }
    }
}

#[test]
fn every_placed_instance_lists_its_own_nodes_and_keeps_outside_ones() {
    let scene = scene_placing_twice();
    let (_, registry) = declared_list_world();
    let authored = listing_file(SECOND_ID);
    for source in [canonical(&authored, &registry), authored] {
        let (mut world, registry) = declared_list_world();
        let outside = world.spawn();
        world.assign_specific_id(outside, SECOND_ID);
        load_node_with_resolver(&mut world, &registry, &scene, &mut OneSource(source)).unwrap();
        for instance in PLACED {
            let holder = world.lookup_by_id(instance).unwrap();
            let target = world
                .lookup_by_id(crate::remap_descendant_id(instance, TARGET_ID))
                .unwrap();
            assert_eq!(listed(&world, holder), vec![target, outside]);
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, acacia_ecs::Component)]
struct RowProbe {
    #[entities]
    bodies: Vec<Entity>,
}

/// A registration whose own codec keeps one row per authored table under
/// `Rows`, each with a blank `Body`, so every resolved body the tests see comes
/// from `with_entity_ref_rows`. A row without a body holds the placeholder.
fn rows_registration() -> NodeComponentDescriptor {
    let deserialize: DeserializeFn = Arc::new(|world, entity, value| {
        let rows = value
            .as_table()
            .and_then(|table| table.get("Rows"))
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        world.add_component(
            entity,
            RowProbe {
                bodies: vec![Entity::PLACEHOLDER; rows],
            },
        );
        Ok(())
    });
    let serialize: SerializeFn = Arc::new(|world, entity| {
        let Some(probe) = world.get_component::<RowProbe>(entity) else {
            return Ok(None);
        };
        Ok(Some(rows_table(probe.bodies.iter().map(|_| String::new()).collect())))
    });
    let default: DefaultFn = Arc::new(|| Ok(Value::Table(Table::new())));
    let type_id = ComponentTypeId::of::<RowProbe>();
    let mut registration = NodeComponentDescriptor::new("RowProbe", type_id, deserialize, Vec::new())
        .with_authoring(serialize, Some(default));
    registration
        .component_descriptor
        .fields
        .push(acacia_api_desc::FieldDescriptor::new(
            "Rows",
            acacia_api_desc::FieldType::Array {
                element: Box::new(acacia_api_desc::FieldType::Table {
                    fields: vec![acacia_api_desc::FieldDescriptor::new(
                        "Body",
                        acacia_api_desc::FieldType::EntityRef,
                    )],
                }),
            },
        ));
    with_entity_ref_rows::<RowProbe>(
        registration,
        "Rows",
        "Body",
        |probe, row| {
            probe
                .bodies
                .get(row)
                .copied()
                .filter(|body| *body != Entity::PLACEHOLDER)
        },
        |probe, row, body| probe.bodies[row] = body,
    )
}

fn rows_table(bodies: Vec<String>) -> Value {
    let rows = bodies
        .into_iter()
        .map(|body| {
            let mut row = Table::new();
            row.insert("Body".to_string(), Value::String(body));
            Value::Table(row)
        })
        .collect();
    let mut table = Table::new();
    table.insert("Rows".to_string(), Value::Array(rows));
    Value::Table(table)
}

fn load_rows(world: &mut World, authored: &Value) -> Result<Entity, crate::error::NodeError> {
    let holder = world.spawn();
    (rows_registration().deserialize_fn)(world, holder, authored)?;
    Ok(holder)
}

fn rows_world() -> (World, Entity, Entity) {
    let mut world = World::new();
    world.register_component::<RowProbe>("RowProbe");
    let first = world.spawn();
    world.assign_specific_id(first, TARGET_ID);
    let second = world.spawn();
    world.assign_specific_id(second, SECOND_ID);
    (world, first, second)
}

fn bodies(world: &World, holder: Entity) -> Vec<Entity> {
    world.get_component::<RowProbe>(holder).unwrap().bodies.clone()
}

#[test]
fn loading_rows_resolves_each_row_and_keeps_rows_without_a_node() {
    let (mut world, first, second) = rows_world();
    let authored = rows_table(vec![
        SECOND_ID.to_string(),
        String::new(),
        uuid::Uuid::nil().to_string(),
        TARGET_ID.to_string(),
    ]);

    let holder = load_rows(&mut world, &authored).unwrap();

    let placeholder = Entity::PLACEHOLDER;
    assert_eq!(bodies(&world, holder), vec![second, placeholder, placeholder, first]);
}

#[test]
fn saving_rows_writes_each_row_node_id_and_a_blank_id_for_the_rest() {
    let (mut world, first, second) = rows_world();
    let unsaved = world.spawn();
    let holder = world.spawn();
    world.add_component(
        holder,
        RowProbe {
            bodies: vec![second, Entity::PLACEHOLDER, unsaved, first],
        },
    );

    let saved = (rows_registration().serialize_fn.unwrap())(&world, holder)
        .unwrap()
        .unwrap();

    let ids = [
        SECOND_ID.hyphenated().to_string(),
        String::new(),
        String::new(),
        TARGET_ID.hyphenated().to_string(),
    ];
    assert_eq!(saved, rows_table(ids.to_vec()));
    let loaded = load_rows(&mut world, &saved).unwrap();
    let placeholder = Entity::PLACEHOLDER;
    assert_eq!(bodies(&world, loaded), vec![second, placeholder, placeholder, first]);
}

#[test]
fn loading_rows_fails_when_one_row_names_no_live_node() {
    let mut world = World::new();
    world.register_component::<RowProbe>("RowProbe");
    let first = world.spawn();
    world.assign_specific_id(first, TARGET_ID);
    let authored = rows_table(vec![TARGET_ID.to_string(), SECOND_ID.to_string()]);

    let error = load_rows(&mut world, &authored).unwrap_err();

    assert_eq!(
        error.to_string(),
        "component deserialization error: RowProbe: field 'Rows[1].Body' does not resolve to a node"
    );
}

#[test]
fn rows_must_be_tables_whose_node_ids_are_uuid_strings() {
    let (mut world, _, _) = rows_world();
    let mut not_rows = Table::new();
    not_rows.insert("Rows".to_string(), Value::String(TARGET_ID.to_string()));
    let mut not_a_table = Table::new();
    not_a_table.insert("Rows".to_string(), Value::Array(vec![Value::Integer(7)]));
    let mut not_a_string = Table::new();
    not_a_string.insert("Body".to_string(), Value::Integer(7));
    let mut bad_body = Table::new();
    bad_body.insert("Rows".to_string(), Value::Array(vec![Value::Table(not_a_string)]));

    for (authored, message) in [
        (Value::Table(not_rows), "field 'Rows' must be an array of tables"),
        (Value::Table(not_a_table), "field 'Rows[0]' must be a table"),
        (Value::Table(bad_body), "field 'Rows[0].Body' must be a node id string"),
    ] {
        let error = load_rows(&mut world, &authored).unwrap_err();
        assert_eq!(
            error.to_string(),
            format!("component deserialization error: RowProbe: {message}")
        );
    }

    let error = load_rows(&mut world, &rows_table(vec!["not-a-node".to_string()])).unwrap_err();
    assert!(
        error
            .to_string()
            .starts_with("component deserialization error: RowProbe: field 'Rows[0].Body' has invalid UUID: "),
        "{error}"
    );
}

#[test]
fn absent_rows_load_as_no_rows() {
    let (mut world, _, _) = rows_world();

    let holder = load_rows(&mut world, &Value::Table(Table::new())).unwrap();

    assert_eq!(bodies(&world, holder), Vec::<Entity>::new());
}

fn rows_node_world() -> (World, NodeComponentRegistry) {
    let mut world = World::new();
    crate::register_node_runtime_components(&mut world);
    world.register_component::<RowProbe>("RowProbe");
    let mut registry = NodeComponentRegistry::new();
    registry.register_custom(rows_registration());
    (world, registry)
}

/// A holder whose rows name its own child and then `outside`.
fn rows_file(outside: uuid::Uuid) -> NodeFile {
    crate::parse_node_file(&format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000004"
name = "Rows"
format_version = {format}

[[node]]
id = "{HOLDER_ID}"
name = "Holder"
dimension = "general"

[[node.components.RowProbe.Rows]]
Body = "{TARGET_ID}"

[[node.components.RowProbe.Rows]]
Body = "{outside}"

[[node]]
id = "{TARGET_ID}"
name = "Target"
dimension = "general"
parent = "{HOLDER_ID}"
"#,
        format = crate::NODE_FILE_FORMAT,
    ))
    .unwrap()
}

#[test]
fn every_spawned_copy_of_a_file_has_rows_naming_its_own_nodes_and_outside_ones() {
    let (mut world, registry) = rows_node_world();
    let outside = world.spawn();
    let outside_id = world.assign_id(outside);
    let authored = rows_file(outside_id);
    for file in [canonical(&authored, &registry), authored] {
        for _ in 0..2 {
            let spawned =
                crate::instantiate_node_file_with_sources(&mut world, &registry, &file, Default::default()).unwrap();
            let holder = spawned.source_entities[&HOLDER_ID];
            assert_eq!(
                bodies(&world, holder),
                vec![spawned.source_entities[&TARGET_ID], outside]
            );
        }
    }
}

#[test]
fn every_placed_instance_has_rows_naming_its_own_nodes_and_outside_ones() {
    let scene = scene_placing_twice();
    let (_, registry) = rows_node_world();
    let authored = rows_file(SECOND_ID);
    for source in [canonical(&authored, &registry), authored] {
        let (mut world, registry) = rows_node_world();
        let outside = world.spawn();
        world.assign_specific_id(outside, SECOND_ID);
        load_node_with_resolver(&mut world, &registry, &scene, &mut OneSource(source)).unwrap();
        for instance in PLACED {
            let holder = world.lookup_by_id(instance).unwrap();
            let target = world
                .lookup_by_id(crate::remap_descendant_id(instance, TARGET_ID))
                .unwrap();
            assert_eq!(bodies(&world, holder), vec![target, outside]);
        }
    }
}
