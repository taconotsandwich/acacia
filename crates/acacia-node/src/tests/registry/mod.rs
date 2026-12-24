use super::*;
use acacia_api_desc::{default_descriptor_key_for_component, default_descriptor_ref_for_component};
use acacia_ecs::World;
use alloc::collections::BTreeMap;
use alloc::sync::Arc;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, acacia_ecs::Component)]
struct TestHealth {
    hp: u32,
    max_hp: u32,
}

#[test]
fn register_and_round_trip() {
    let mut world = World::new();
    world.register_component::<TestHealth>("TestHealth");

    let mut registry = NodeComponentRegistry::new();
    registry.register_runtime::<TestHealth>("TestHealth");

    let entity = world.spawn();
    let original = TestHealth { hp: 75, max_hp: 100 };
    world.add_component(entity, original);

    // Serialize
    let descriptor = registry.get_by_name("TestHealth").unwrap();
    let value = (descriptor.serialize_fn.as_ref().unwrap())(&world, entity)
        .unwrap()
        .unwrap();

    // Deserialize into a new entity
    let entity2 = world.spawn();
    (descriptor.deserialize_fn)(&mut world, entity2, &value).unwrap();

    let loaded = world.get_component::<TestHealth>(entity2).unwrap();
    assert_eq!(*loaded, original);
}

#[test]
fn serialize_returns_none_for_missing_component() {
    let mut world = World::new();
    world.register_component::<TestHealth>("TestHealth");

    let mut registry = NodeComponentRegistry::new();
    registry.register_runtime::<TestHealth>("TestHealth");

    let entity = world.spawn();
    let descriptor = registry.get_by_name("TestHealth").unwrap();
    assert!(
        (descriptor.serialize_fn.as_ref().unwrap())(&world, entity)
            .unwrap()
            .is_none()
    );
}

#[test]
fn get_by_name_and_type_id() {
    let mut registry = NodeComponentRegistry::new();
    registry.register_runtime::<TestHealth>("TestHealth");

    assert!(registry.get_by_name("TestHealth").is_some());
    assert!(registry.get_by_name("Nonexistent").is_none());

    let type_id = ComponentTypeId::of::<TestHealth>();
    assert_eq!(registry.get_name_by_type_id(type_id), Some("TestHealth"));
}

#[test]
fn a_stored_component_is_found_by_its_name_its_key_and_its_id() {
    let mut registry = NodeComponentRegistry::new();
    registry.register_runtime::<TestHealth>("TestHealth");
    registry.register_runtime::<TestHealth>("TestArmor");
    let armor = default_descriptor_ref_for_component("TestArmor");

    for stored in ["TestArmor", armor.key.as_str(), &armor.id.to_string()] {
        assert_eq!(
            registry.get_by_stored_key(stored).unwrap().name,
            "TestArmor",
            "{stored}"
        );
    }

    let unknown = default_descriptor_ref_for_component("Nonexistent");
    for stored in ["Nonexistent", unknown.key.as_str(), &unknown.id.to_string(), ""] {
        assert!(registry.get_by_stored_key(stored).is_none(), "{stored}");
    }
}

#[test]
fn descriptors_follow_declaration_order_and_replacement_keeps_its_slot() {
    const ORDER: [&str; 10] = [
        "Zulu", "Alpha", "Kilo", "Beta", "Tango", "Delta", "Sierra", "Echo", "Romeo", "Foxtrot",
    ];

    for _ in 0..2 {
        let mut registry = NodeComponentRegistry::new();
        for name in ORDER {
            registry.register_runtime::<TestHealth>(name);
        }
        let names = |registry: &NodeComponentRegistry| {
            registry
                .descriptors()
                .map(|descriptor| descriptor.name)
                .collect::<Vec<_>>()
        };
        assert_eq!(names(&registry), ORDER);

        registry.register_custom(NodeComponentDescriptor::new(
            "Kilo",
            ComponentTypeId::of::<TestHealth>(),
            Arc::new(|_, _, _| Ok(())),
            vec!["Required"],
        ));
        assert_eq!(names(&registry), ORDER);
        assert_eq!(registry.requires("Kilo"), &["Required"]);
    }
}

#[test]
fn custom_descriptor() {
    let mut registry = NodeComponentRegistry::new();
    let descriptor = NodeComponentDescriptor {
        name: "Custom",
        descriptor: default_descriptor_ref_for_component("Custom"),
        component_descriptor: acacia_api_desc::component_descriptor!(
            default_descriptor_key_for_component("Custom"),
            "Custom",
            "Custom",
            ComponentCategory::Custom("test".to_string()),
            ComponentClassification::authoring(),
            ComponentDimension::Any,
        ),
        type_id: ComponentTypeId::of::<TestHealth>(),
        serialize_fn: Some(Arc::new(|_world, _entity| {
            Ok(Some(acacia_binary::Value::String("custom".into())))
        })),
        deserialize_fn: Arc::new(|_world, _entity, _value| Ok(())),
        default_fn: None,
        requires: Vec::new(),
        asset_dependency_fn: None,
    };
    registry.register_custom(descriptor);

    assert!(registry.get_by_name("Custom").is_some());
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default, acacia_ecs::Component)]
struct TestDefaultComponent {
    value: u32,
}

#[test]
fn register_with_default_provides_default_fn() {
    let mut world = World::new();
    world.register_component::<TestDefaultComponent>("TestDefaultComponent");

    let mut registry = NodeComponentRegistry::new();
    registry.register_runtime_with_default::<TestDefaultComponent>("TestDefaultComponent");

    let descriptor = registry.get_by_name("TestDefaultComponent").unwrap();
    let default_fn = descriptor.default_fn.as_ref().expect("should have default_fn");
    let value = default_fn().unwrap();

    let table = value.as_table().expect("default should be a table");
    assert_eq!(table.get("value").unwrap().as_integer(), Some(0));
}

#[test]
fn register_without_default_has_none() {
    let mut registry = NodeComponentRegistry::new();
    registry.register_runtime::<TestHealth>("TestHealth");

    let descriptor = registry.get_by_name("TestHealth").unwrap();
    assert!(descriptor.default_fn.is_none());
}

#[derive(Deserialize, Default, acacia_ecs::Component)]
#[component(clone = never)]
struct FailingSerialize;

impl Serialize for FailingSerialize {
    fn serialize<S>(&self, _serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        Err(serde::ser::Error::custom("intentional serialization failure"))
    }
}

#[test]
fn generated_authoring_functions_propagate_serialization_errors() {
    let mut world = World::new();
    world.register_component::<FailingSerialize>("FailingSerialize");
    let entity = world.spawn();
    world.add_component(entity, FailingSerialize);

    let mut registry = NodeComponentRegistry::new();
    registry.register_runtime_with_default::<FailingSerialize>("FailingSerialize");
    let descriptor = registry.get_by_name("FailingSerialize").unwrap();

    assert!(matches!(
        descriptor.serialize_fn.as_ref().unwrap()(&world, entity),
        Err(NodeError::ComponentSerialize { .. })
    ));
    assert!(matches!(
        descriptor.default_fn.as_ref().unwrap()(),
        Err(NodeError::ComponentSerialize { .. })
    ));
}

#[test]
fn field_ids_resolve_to_top_level_and_nested_fields() {
    let mut registry = NodeComponentRegistry::new();
    registry.register_with_fields::<TestHealth>(
        "TestHealth",
        vec![
            acacia_api_desc::field_descriptor!("hp", "HP", FieldType::U32),
            acacia_api_desc::field_descriptor!(
                "limits",
                "Limits",
                FieldType::Table {
                    fields: vec![acacia_api_desc::field_descriptor!("max_hp", "Max HP", FieldType::U32)],
                }
            ),
        ],
    );
    let component = registry.get_by_name("TestHealth").unwrap();
    let component_id = component.descriptor.id;
    let field_id = |path: &str| FieldId::from_component_field(&component.component_descriptor.key, path);

    let top = registry.get_field_by_ids(component_id, field_id("hp")).unwrap();
    assert_eq!(top.component.name, "TestHealth");
    assert_eq!(top.field.name, "hp");
    assert_eq!(top.field_path, ["hp"]);

    let nested = registry
        .get_field_by_ids(component_id, field_id("limits.max_hp"))
        .unwrap();
    assert_eq!(nested.field.name, "max_hp");
    assert_eq!(nested.field_path, ["limits", "max_hp"]);

    assert!(registry.get_field_by_ids(component_id, field_id("max_hp")).is_none());
}

#[test]
fn requires_field_default_empty() {
    let mut registry = NodeComponentRegistry::new();
    registry.register_runtime::<TestHealth>("TestHealth");
    assert!(registry.requires("TestHealth").is_empty());
}

#[test]
fn default_descriptor_keys_use_package_owned_namespaces() {
    assert_eq!(
        default_descriptor_key_for_component("Camera2D").as_str(),
        "acacia.render2d.Camera2D"
    );
    assert_eq!(
        default_descriptor_key_for_component("Camera3D").as_str(),
        "acacia.render3d.Camera3D"
    );
    assert_eq!(
        default_descriptor_key_for_component("Collider2D").as_str(),
        "acacia.physics2d.Collider2D"
    );
    assert_eq!(
        default_descriptor_key_for_component("Rigidbody3D").as_str(),
        "acacia.physics3d.Rigidbody3D"
    );
    assert_eq!(
        default_descriptor_key_for_component("NavMeshAgent2D").as_str(),
        "acacia.navigation2d.NavMeshAgent2D"
    );
    assert_eq!(
        default_descriptor_key_for_component("NavMeshAgent3D").as_str(),
        "acacia.navigation3d.NavMeshAgent3D"
    );
    assert_eq!(
        default_descriptor_key_for_component("UnmappedComponent").as_str(),
        "acacia.component.UnmappedComponent"
    );
    assert_eq!(
        default_descriptor_key_for_component("LineRenderer").as_str(),
        "acacia.render3d.LineRenderer"
    );
    assert_eq!(
        default_descriptor_key_for_component("ParticleSystem2D").as_str(),
        "acacia.particles2d.ParticleSystem2D"
    );
    assert_eq!(
        default_descriptor_key_for_component("ParticleSystem3D").as_str(),
        "acacia.particles3d.ParticleSystem3D"
    );
    assert_eq!(
        default_descriptor_key_for_component("WaterSurface").as_str(),
        "acacia.water.WaterSurface"
    );
    assert_eq!(
        default_descriptor_key_for_component("Buoyancy").as_str(),
        "acacia.water.Buoyancy"
    );
    assert_eq!(
        default_descriptor_key_for_component("CpuParticleSystem3D").as_str(),
        "acacia.particles3d.CpuParticleSystem3D"
    );
    assert_eq!(
        default_descriptor_key_for_component("GpuParticleSystem2D").as_str(),
        "acacia.particles2d.GpuParticleSystem2D"
    );
    assert_eq!(
        default_descriptor_key_for_component("Atmosphere").as_str(),
        "acacia.environment.Atmosphere"
    );
    assert_eq!(
        default_descriptor_key_for_component("SkyCubemap").as_str(),
        "acacia.environment.SkyCubemap"
    );
}

#[test]
fn animator_descriptor_keys_match_the_shared_managed_fixture() {
    let fixture: BTreeMap<String, String> = serde_json::from_str(include_str!(
        "../../../../../dotnet/Acacia/Engine/Tests/Fixtures/animator_descriptor_keys.json"
    ))
    .unwrap();

    assert_eq!(fixture.len(), 2);
    for (name, key) in &fixture {
        assert_eq!(default_descriptor_key_for_component(name).as_str(), key);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, acacia_ecs::Component)]
#[serde(default)]
struct TestMotor {
    speed: u32,
}

impl Default for TestMotor {
    fn default() -> Self {
        Self { speed: 7 }
    }
}

#[test]
fn add_default_component_adds_the_defaults_and_refuses_a_group() {
    let mut world = World::new();
    world.register_component::<TestMotor>("TestMotor");
    let mut registry = NodeComponentRegistry::new();
    let mut motor = component_descriptor(
        DescriptorKey::new("acacia.test.Motor").unwrap(),
        "TestMotor",
        ComponentDimension::Any,
    );
    let group = DescriptorKey::new("acacia.test.Drive").unwrap();
    motor.groups.push(DescriptorRef::new(group.clone()));
    registry.register_with_component_descriptor::<TestMotor>("TestMotor", motor);
    world.insert_resource(registry);
    let entity = world.spawn();

    assert!(!has_component_by_key(&world, entity, "acacia.test.Drive"));
    assert!(matches!(
        add_default_component(&mut world, entity, "acacia.test.Drive"),
        Err(NodeError::ComponentGroup { .. })
    ));
    assert!(matches!(
        add_default_component(&mut world, entity, "acacia.test.Missing"),
        Err(NodeError::UnknownComponent(key)) if key == "acacia.test.Missing"
    ));

    assert_eq!(
        add_default_component(&mut world, entity, "acacia.test.Motor").unwrap(),
        "TestMotor"
    );
    assert_eq!(world.get_component::<TestMotor>(entity).unwrap().speed, 7);
    assert!(has_component_by_key(&world, entity, "acacia.test.Motor"));
    assert!(has_component_by_key(&world, entity, "acacia.test.Drive"));
}

#[cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]
#[test]
fn the_node_components_are_added_at_their_own_defaults() {
    use acacia_ecs::layers::RenderLayers;
    use acacia_ecs::{Transform2D, Transform3D, WorldTransform2D, WorldTransform3D};

    let mut world = World::new();
    crate::plugin::ensure_node_runtime(&mut world);
    let mut added = |key: &str| {
        let entity = world.spawn();
        add_default_component(&mut world, entity, key).unwrap();
        entity
    };
    let flat = added("acacia.core.Transform2D");
    let flat_world = added("acacia.core.WorldTransform2D");
    let spatial = added("acacia.core.Transform3D");
    let spatial_world = added("acacia.core.WorldTransform3D");
    let layers = added("acacia.core.RenderLayers");

    assert_eq!(
        *world.get_component::<Transform2D>(flat).unwrap(),
        Transform2D::default()
    );
    assert_eq!(
        *world.get_component::<WorldTransform2D>(flat_world).unwrap(),
        WorldTransform2D::default()
    );
    assert_eq!(
        *world.get_component::<Transform3D>(spatial).unwrap(),
        Transform3D::default()
    );
    assert_eq!(
        *world.get_component::<WorldTransform3D>(spatial_world).unwrap(),
        WorldTransform3D::default()
    );
    assert_eq!(
        *world.get_component::<RenderLayers>(layers).unwrap(),
        RenderLayers::default()
    );
}

#[test]
fn a_render_layers_mask_that_is_no_u32_is_refused() {
    let mut world = World::new();
    crate::plugin::ensure_node_runtime(&mut world);
    let registry = world.remove_resource::<NodeComponentRegistry>().unwrap();
    let descriptor = registry.get_by_name("RenderLayers").unwrap();
    let mut decode = |mask: acacia_binary::Value| {
        let entity = world.spawn();
        let mut table = acacia_binary::Table::new();
        table.insert("mask".to_string(), mask);
        (descriptor.deserialize_fn)(&mut world, entity, &acacia_binary::Value::Table(table))
            .map(|()| {
                world
                    .get_component::<acacia_ecs::layers::RenderLayers>(entity)
                    .unwrap()
                    .0
            })
            .map_err(|error| error.to_string())
    };

    assert_eq!(decode(acacia_binary::Value::Integer(i64::from(u32::MAX))), Ok(u32::MAX));
    for (mask, reason) in [
        (acacia_binary::Value::Integer(-1), "must fit in u32"),
        (acacia_binary::Value::Integer(1 << 32), "must fit in u32"),
        (acacia_binary::Value::Boolean(true), "must be an integer"),
    ] {
        let error = decode(mask).unwrap_err();
        assert!(error.contains(reason), "{error}");
    }
}
