use alloc::sync::Arc;

use acacia_api_desc as desc;
use acacia_core::{AssetId, ComponentTypeId};
use acacia_ecs::World;

use super::equivalence::{
    assert_registrations_equivalent, descriptor_id_report, descriptor_report, registration_report, value_report,
};
use super::{DescriptorField, NodeComponent};
use crate::error::NodeError;
use crate::registry::{NodeComponentDescriptor, NodeComponentRegistry};

mod attribute_syntax;

const KEY: &str = "acacia.test.DerivedProbe";

/// Exercises the whole attribute vocabulary in one component: a renamed field,
/// an explicit display name, a spelled default, an inspector attribute marker,
/// and a runtime-only field that never reaches the authored table.
#[derive(Debug, Clone, PartialEq, crate::NodeComponent, acacia_ecs::Component)]
#[node_component(
    key = "acacia.test.DerivedProbe",
    name = "DerivedProbe",
    category = Core,
    dimension = Requires2D,
    role = Server
)]
struct DerivedProbe {
    #[node_component(rename = "Clip")]
    clip: AssetId,
    #[node_component(rename = "Speed", default = 1.0)]
    speed: f32,
    #[node_component(rename = "SortLayer")]
    sort_layer: u8,
    #[node_component(rename = "Mask", display = "Layer Mask", attribute = "Flags")]
    mask: u32,
    #[node_component(rename = "Label", default = String::from("probe"))]
    label: String,
    #[node_component(skip)]
    runtime_cursor: f32,
}

impl DerivedProbe {
    fn sample(clip: AssetId) -> Self {
        Self {
            clip,
            speed: 2.5,
            sort_layer: 3,
            mask: 9,
            label: "authored".to_string(),
            runtime_cursor: 12.0,
        }
    }
}

/// The same registration written the way the tree writes them today, so the
/// harness has a hand-written side to compare against.
fn hand_written_registration() -> NodeComponentDescriptor {
    let deserialize_fn: crate::registry::DeserializeFn = Arc::new(|world, entity, value| {
        let table = value.as_table().ok_or_else(|| NodeError::ComponentDeserialize {
            component: "DerivedProbe".to_string(),
            message: "expected value table".to_string(),
        })?;
        let clip = match table.get("Clip") {
            Some(value) => AssetId::decode_field("DerivedProbe", "Clip", value)?,
            None => AssetId::NIL,
        };
        let speed = match table.get("Speed") {
            Some(value) => f32::decode_field("DerivedProbe", "Speed", value)?,
            None => 1.0,
        };
        let sort_layer = match table.get("SortLayer") {
            Some(value) => u8::decode_field("DerivedProbe", "SortLayer", value)?,
            None => 0,
        };
        let mask = match table.get("Mask") {
            Some(value) => u32::decode_field("DerivedProbe", "Mask", value)?,
            None => 0,
        };
        let label = match table.get("Label") {
            Some(value) => String::decode_field("DerivedProbe", "Label", value)?,
            None => "probe".to_string(),
        };
        world.add_component(
            entity,
            DerivedProbe {
                clip,
                speed,
                sort_layer,
                mask,
                label,
                runtime_cursor: 0.0,
            },
        );
        Ok(())
    });

    let mut component_descriptor = desc::component_descriptor!(
        desc::DescriptorKey::new(KEY).unwrap(),
        "DerivedProbe",
        "Derived Probe",
        desc::ComponentCategory::Core,
        desc::ComponentClassification::authoring(),
        desc::ComponentDimension::Requires2D,
    );
    component_descriptor.role = desc::RoleScope::Server;
    component_descriptor.fields.push(desc::field_descriptor!(
        "Clip",
        "Clip",
        desc::FieldType::AssetRef { asset_type: None },
    ));
    component_descriptor
        .fields
        .push(desc::field_descriptor!("Speed", "Speed", desc::FieldType::F32,));
    component_descriptor
        .fields
        .push(desc::field_descriptor!("SortLayer", "Sort Layer", desc::FieldType::U8,));
    let mask_field = {
        let mut mask_field = desc::field_descriptor!("Mask", "Layer Mask", desc::FieldType::U32);
        mask_field.attributes.push(desc::FieldAttribute::marker("Flags"));
        mask_field
    };
    component_descriptor.fields.push(mask_field);
    component_descriptor
        .fields
        .push(desc::field_descriptor!("Label", "Label", desc::FieldType::String,));

    let serialize_fn: crate::registry::SerializeFn = Arc::new(|world, entity| {
        let Some(probe) = world.get_component::<DerivedProbe>(entity) else {
            return Ok(None);
        };
        let mut table = acacia_binary::Table::new();
        table.insert("Clip".to_string(), acacia_binary::Value::String(probe.clip.to_string()));
        table.insert("Speed".to_string(), acacia_binary::Value::Float(probe.speed as f64));
        table.insert(
            "SortLayer".to_string(),
            acacia_binary::Value::Integer(probe.sort_layer as i64),
        );
        table.insert("Mask".to_string(), acacia_binary::Value::Integer(probe.mask as i64));
        table.insert("Label".to_string(), acacia_binary::Value::String(probe.label.clone()));
        Ok(Some(acacia_binary::Value::Table(table)))
    });
    let default_fn: crate::registry::DefaultFn = Arc::new(|| {
        let mut table = acacia_binary::Table::new();
        table.insert(
            "Clip".to_string(),
            acacia_binary::Value::String(AssetId::NIL.to_string()),
        );
        table.insert("Speed".to_string(), acacia_binary::Value::Float(1.0));
        table.insert("SortLayer".to_string(), acacia_binary::Value::Integer(0));
        table.insert("Mask".to_string(), acacia_binary::Value::Integer(0));
        table.insert("Label".to_string(), acacia_binary::Value::String("probe".to_string()));
        Ok(acacia_binary::Value::Table(table))
    });

    NodeComponentDescriptor::with_component_descriptor(
        "DerivedProbe",
        component_descriptor,
        ComponentTypeId::of::<DerivedProbe>(),
        deserialize_fn,
        Vec::new(),
    )
    .with_authoring(serialize_fn, Some(default_fn))
}

fn world_with_sample(clip: AssetId) -> (World, acacia_core::Entity) {
    let mut world = World::new();
    world.register_component::<DerivedProbe>("DerivedProbe");
    let entity = world.spawn();
    world.add_component(entity, DerivedProbe::sample(clip));
    (world, entity)
}

#[test]
fn derived_registration_matches_the_hand_written_one() {
    let clip = AssetId::new();
    let (mut world, entity) = world_with_sample(clip);
    assert_registrations_equivalent(
        &hand_written_registration(),
        &DerivedProbe::node_component_registration(),
        &mut world,
        entity,
    );
}

#[test]
fn a_derived_descriptor_has_the_role_the_component_spells() {
    #[derive(Clone, crate::NodeComponent, acacia_ecs::Component)]
    #[node_component(key = "acacia.test.Everywhere", category = Core)]
    struct Everywhere {
        value: f32,
    }

    let server = DerivedProbe::component_descriptor();
    assert_eq!(server.role, desc::RoleScope::Server);
    assert!(descriptor_report(&server).contains("\nrole Server\n"));

    let everywhere = Everywhere::component_descriptor();
    assert_eq!(everywhere.role, desc::RoleScope::Any);
    assert!(descriptor_report(&everywhere).contains("\nrole Any\n"));
}

#[test]
fn derived_descriptor_ids_are_seeded_by_the_descriptor_key() {
    let descriptor = DerivedProbe::component_descriptor();
    let key = desc::DescriptorKey::new(KEY).unwrap();
    assert_eq!(descriptor.id, key.descriptor_id());
    assert_eq!(descriptor.key, key);
    descriptor.validate().expect("derived descriptor validates");

    let report = descriptor_report(&descriptor);
    for field in ["Clip", "Speed", "SortLayer", "Mask", "Label"] {
        let id = desc::FieldId::from_component_field(&key, field);
        assert!(
            report.contains(&id.to_string()),
            "field '{field}' id is missing from the report"
        );
    }
}

#[test]
fn descriptor_id_report_names_the_key_and_every_field_path_id() {
    let mut descriptor = DerivedProbe::component_descriptor();
    let nested = descriptor.fields[1].clone();
    descriptor.fields[0].ty = desc::FieldType::Table { fields: vec![nested] };
    descriptor.fields.truncate(1);
    let key = desc::DescriptorKey::new(KEY).unwrap();

    assert_eq!(
        descriptor_id_report(&descriptor),
        format!(
            "key {key}\nid {}\nfield 0 Clip\n  id {}\nfield 0 Clip.Speed\n  id {}\n",
            key.descriptor_id(),
            desc::FieldId::from_component_field(&key, "Clip"),
            desc::FieldId::from_component_field(&key, "Clip.Speed"),
        )
    );
}

#[test]
fn skipped_fields_are_absent_from_the_schema_and_both_codecs() {
    let descriptor = DerivedProbe::component_descriptor();
    let names: Vec<&str> = descriptor.fields.iter().map(|field| field.name.as_str()).collect();
    assert_eq!(names, ["Clip", "Speed", "SortLayer", "Mask", "Label"]);

    let encoded = DerivedProbe::sample(AssetId::new()).encode_component();
    let table = encoded.as_table().unwrap();
    assert!(table.get("runtime_cursor").is_none());

    let decoded = DerivedProbe::decode_component(&encoded).unwrap();
    assert_eq!(decoded.runtime_cursor, 0.0);
}

#[test]
fn spelled_defaults_fill_missing_keys_and_seed_the_default_value() {
    let empty = acacia_binary::Value::Table(acacia_binary::Table::new());
    let decoded = DerivedProbe::decode_component(&empty).unwrap();
    assert_eq!(decoded.clip, AssetId::NIL);
    assert_eq!(decoded.speed, 1.0);
    assert_eq!(decoded.sort_layer, 0);
    assert_eq!(decoded.label, "probe");

    assert_eq!(
        value_report(&DerivedProbe::default_component_value()),
        value_report(&DerivedProbe::sample(AssetId::NIL).encode_component())
            .replace("float 2.5", "float 1.0")
            .replace("int 3", "int 0")
            .replace("int 9", "int 0")
            .replace("string \"authored\"", "string \"probe\"")
    );
}

#[test]
fn decode_diagnostics_name_the_component_and_the_field() {
    let mut table = acacia_binary::Table::new();
    table.insert("Speed".to_string(), acacia_binary::Value::Boolean(true));
    let error = DerivedProbe::decode_component(&acacia_binary::Value::Table(table)).unwrap_err();
    assert_eq!(
        error.to_string(),
        "component deserialization error: DerivedProbe: field 'Speed' must be a float"
    );

    let error = DerivedProbe::decode_component(&acacia_binary::Value::Integer(1)).unwrap_err();
    assert_eq!(
        error.to_string(),
        "component deserialization error: DerivedProbe: expected value table"
    );
}

#[test]
fn narrow_integer_fields_reject_out_of_range_values() {
    let mut table = acacia_binary::Table::new();
    table.insert("SortLayer".to_string(), acacia_binary::Value::Integer(256));
    let error = DerivedProbe::decode_component(&acacia_binary::Value::Table(table)).unwrap_err();
    assert_eq!(
        error.to_string(),
        "component deserialization error: DerivedProbe: field 'SortLayer' must be between 0 and 255"
    );
}

#[test]
fn narrow_integer_descriptor_fields_keep_their_exact_widths() {
    for (actual, expected_ty, expected_kind) in [
        (
            <i8 as DescriptorField>::descriptor_field_type(),
            desc::FieldType::I8,
            "i8",
        ),
        (
            <i16 as DescriptorField>::descriptor_field_type(),
            desc::FieldType::I16,
            "i16",
        ),
        (
            <u8 as DescriptorField>::descriptor_field_type(),
            desc::FieldType::U8,
            "u8",
        ),
        (
            <u16 as DescriptorField>::descriptor_field_type(),
            desc::FieldType::U16,
            "u16",
        ),
    ] {
        assert_eq!(actual, expected_ty);
        assert_eq!(
            serde_json::to_value(actual).unwrap(),
            serde_json::json!({ "kind": expected_kind })
        );
    }
}

#[test]
fn u64_component_fields_round_trip_above_i64_max() {
    #[derive(Debug, Clone, PartialEq, crate::NodeComponent, acacia_ecs::Component)]
    #[node_component(key = "acacia.test.U64Derived", category = Core)]
    struct U64Derived {
        #[node_component(rename = "Seed", default = u64::MAX)]
        seed: u64,
    }

    #[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, acacia_ecs::Component)]
    struct U64Serde {
        seed: u64,
    }
    impl Default for U64Serde {
        fn default() -> Self {
            Self { seed: u64::MAX }
        }
    }

    for sample in [0_u64, i64::MAX as u64, i64::MAX as u64 + 1, u64::MAX] {
        let encoded = sample.encode_field();
        if let Ok(signed) = i64::try_from(sample) {
            assert_eq!(encoded, acacia_binary::Value::Integer(signed));
        } else {
            assert_eq!(encoded, acacia_binary::Value::String(sample.to_string()));
        }
        assert_eq!(u64::decode_field("U64Derived", "Seed", &encoded).unwrap(), sample);

        let derived = U64Derived { seed: sample };
        assert_eq!(
            U64Derived::decode_component(&derived.encode_component()).unwrap(),
            derived
        );

        let mut descriptor = desc::component_descriptor!(
            desc::DescriptorKey::new("acacia.test.U64Serde").unwrap(),
            "U64Serde",
            "U64 Serde",
            desc::ComponentCategory::Core,
            desc::ComponentClassification::authoring(),
            desc::ComponentDimension::Any,
        );
        descriptor
            .fields
            .push(desc::field_descriptor!("seed", "Seed", desc::FieldType::U64));
        let serde_reg = NodeComponentDescriptor::serde_with_default::<U64Serde>("U64Serde", descriptor);
        let mut world = World::new();
        world.register_component::<U64Serde>("U64Serde");
        let entity = world.spawn();
        world.add_component(entity, U64Serde { seed: sample });
        let serialized = (serde_reg.serialize_fn.as_ref().unwrap())(&world, entity)
            .unwrap()
            .unwrap();
        let target = world.spawn();
        (serde_reg.deserialize_fn)(&mut world, target, &serialized).unwrap();
        assert_eq!(world.get_component::<U64Serde>(target).unwrap().seed, sample);
    }

    assert!(u64::decode_field("U64Derived", "Seed", &acacia_binary::Value::Integer(-1)).is_err());
    assert!(
        u64::decode_field(
            "U64Derived",
            "Seed",
            &acacia_binary::Value::String("18446744073709551616".to_string())
        )
        .is_err()
    );
}

struct ProbeAsset;

impl acacia_core::Resource for ProbeAsset {}

impl acacia_core::Asset for ProbeAsset {
    const TYPE_NAME: &'static str = "ProbeAsset";
}

#[test]
fn asset_handle_fields_are_asset_references_on_the_wire() {
    assert_eq!(
        <acacia_loader::Handle<ProbeAsset> as DescriptorField>::descriptor_field_type(),
        desc::FieldType::AssetRef {
            asset_type: Some(desc::DescriptorRef::new(
                desc::DescriptorKey::new("ProbeAsset").unwrap()
            ))
        }
    );

    let id = AssetId::new();
    let handle = acacia_loader::Handle::<ProbeAsset>::new(id);
    let encoded = handle.encode_field();
    assert_eq!(encoded, acacia_binary::Value::String(id.to_string()));

    let decoded = acacia_loader::Handle::<ProbeAsset>::decode_field("Probe", "Mesh", &encoded)
        .expect("an asset id string decodes into a handle");
    assert_eq!(decoded.id(), id);

    let missing = <acacia_loader::Handle<ProbeAsset> as DescriptorField>::descriptor_default();
    assert_eq!(missing.id(), AssetId::NIL);
}

#[test]
fn typed_asset_references_keep_their_asset_kind_and_round_trip_ids() {
    use acacia_core::AssetRef;
    assert_eq!(
        AssetRef::<ProbeAsset>::descriptor_field_type(),
        <acacia_loader::Handle<ProbeAsset> as DescriptorField>::descriptor_field_type()
    );
    let id = AssetId::new();
    let reference = AssetRef::<ProbeAsset>::new(id);
    let decoded = AssetRef::<ProbeAsset>::decode_field("Probe", "Asset", &reference.encode_field()).unwrap();
    assert_eq!(decoded.id(), id);
    let cleared =
        AssetRef::<ProbeAsset>::decode_field("Probe", "Asset", &acacia_binary::Value::String(String::new())).unwrap();
    assert!(cleared.is_nil());
    let zero = AssetRef::<ProbeAsset>::decode_field("Probe", "Asset", &acacia_binary::Value::Integer(0)).unwrap();
    assert!(zero.is_nil());
}

/// The editor's reference picker clears a field to the empty string, which
/// reads back as no asset rather than as a malformed id.
#[test]
fn empty_asset_fields_read_as_no_asset() {
    let empty = acacia_binary::Value::String(String::new());

    assert_eq!(
        AssetId::decode_field("Probe", "Clip", &empty).expect("an empty id is no asset"),
        AssetId::NIL
    );
    let handle = acacia_loader::Handle::<ProbeAsset>::decode_field("Probe", "Mesh", &empty)
        .expect("an empty id is an unset handle");
    assert_eq!(handle.id(), AssetId::NIL);

    let mut table = acacia_binary::Table::new();
    table.insert("Clip".to_string(), empty);
    let decoded = DerivedProbe::decode_component(&acacia_binary::Value::Table(table)).expect("an empty clip decodes");
    assert_eq!(decoded.clip, AssetId::NIL);
}

#[test]
fn asset_handle_fields_reject_values_that_are_not_asset_ids() {
    let error = acacia_loader::Handle::<ProbeAsset>::decode_field("Probe", "Mesh", &acacia_binary::Value::Integer(1))
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "component deserialization error: Probe: field 'Mesh' must be an asset id string"
    );

    let error = acacia_loader::Handle::<ProbeAsset>::decode_field(
        "Probe",
        "Mesh",
        &acacia_binary::Value::String("not-a-uuid".to_string()),
    )
    .unwrap_err();
    assert!(
        error
            .to_string()
            .starts_with("component deserialization error: Probe: field 'Mesh' must be a valid asset id: "),
        "unexpected diagnostic: {error}"
    );
}

#[test]
fn derived_registration_resolves_through_the_registry() {
    let mut registry = NodeComponentRegistry::new();
    registry.register_custom(DerivedProbe::node_component_registration());

    let key = desc::DescriptorKey::new(KEY).unwrap();
    let registration = registry
        .get_by_descriptor_key(&key)
        .expect("the derived registration resolves by descriptor key");
    assert_eq!(registration.name, "DerivedProbe");
    assert!(registration.serialize_fn.is_some());
    assert!(registration.default_fn.is_some());
    assert_eq!(
        registry.get_name_by_type_id(ComponentTypeId::of::<DerivedProbe>()),
        Some("DerivedProbe")
    );
}

#[test]
fn vec2_array_fields_map_to_vec2_and_accept_numeric_pairs() {
    assert_eq!(
        <[f32; 2] as DescriptorField>::descriptor_field_type(),
        desc::FieldType::Vec2
    );
    assert_eq!(<[f32; 2] as DescriptorField>::descriptor_default(), [0.0, 0.0]);

    let encoded = [960.0_f32, 540.0].encode_field();
    let decoded = <[f32; 2]>::decode_field("UICanvas", "ReferenceResolution", &encoded).unwrap();
    assert_eq!(decoded, [960.0, 540.0]);

    let from_ints = acacia_binary::Value::Array(vec![
        acacia_binary::Value::Integer(1920),
        acacia_binary::Value::Float(1080.5),
    ]);
    let decoded_ints = <[f32; 2]>::decode_field("UICanvas", "ReferenceResolution", &from_ints).unwrap();
    assert_eq!(decoded_ints, [1920.0, 1080.5]);

    assert!(
        <[f32; 2]>::decode_field(
            "UICanvas",
            "ReferenceResolution",
            &acacia_binary::Value::Array(vec![acacia_binary::Value::Float(1.0)]),
        )
        .is_err()
    );
    assert!(<[f32; 2]>::decode_field("UICanvas", "ReferenceResolution", &acacia_binary::Value::Float(1.0)).is_err());
}

#[test]
fn sort_layer_and_order_fields_are_authored_as_integers() {
    use acacia_app::{SortLayer, SortOrder};
    use acacia_binary::Value;

    assert_eq!(SortLayer::descriptor_field_type(), desc::FieldType::U8);
    assert_eq!(SortOrder::descriptor_field_type(), desc::FieldType::I16);
    assert_eq!(SortLayer::descriptor_default(), SortLayer::new(0));
    assert_eq!(SortOrder::descriptor_default(), SortOrder::new(0));
    assert_eq!(SortLayer::new(3).encode_field(), Value::Integer(3));
    assert_eq!(SortOrder::new(-4).encode_field(), Value::Integer(-4));
    assert_eq!(
        SortLayer::decode_field("Probe", "SortLayer", &Value::Integer(255)).unwrap(),
        SortLayer::new(u8::MAX)
    );
    assert_eq!(
        SortOrder::decode_field("Probe", "SortOrder", &Value::Integer(-32768)).unwrap(),
        SortOrder::new(i16::MIN)
    );
    let layer_error = SortLayer::decode_field("Probe", "SortLayer", &Value::Integer(256)).unwrap_err();
    assert_eq!(
        layer_error.to_string(),
        "component deserialization error: Probe: field 'SortLayer' must be between 0 and 255"
    );
    let order_error = SortOrder::decode_field("Probe", "SortOrder", &Value::Integer(32768)).unwrap_err();
    assert_eq!(
        order_error.to_string(),
        "component deserialization error: Probe: field 'SortOrder' must be between -32768 and 32767"
    );
}

#[test]
fn color_fields_are_rgba_arrays_that_default_to_white() {
    use acacia_binary::Value;
    use acacia_core::Color;

    assert_eq!(
        <Color as DescriptorField>::descriptor_field_type(),
        desc::FieldType::Color
    );
    assert_eq!(<Color as DescriptorField>::descriptor_default(), Color::WHITE);

    let color = Color::new(0.25, 0.5, 0.75, 1.0);
    assert_eq!(
        color.encode_field(),
        Value::Array(vec![
            Value::Float(0.25),
            Value::Float(0.5),
            Value::Float(0.75),
            Value::Float(1.0)
        ])
    );
    assert_eq!(
        Color::decode_field("Text", "Color", &color.encode_field()).unwrap(),
        color
    );
    let from_ints = Value::Array(vec![
        Value::Integer(1),
        Value::Integer(0),
        Value::Float(0.5),
        Value::Integer(1),
    ]);
    assert_eq!(
        Color::decode_field("Text", "Color", &from_ints).unwrap(),
        Color::new(1.0, 0.0, 0.5, 1.0)
    );

    let message = |value: &Value| match Color::decode_field("Text", "Color", value) {
        Err(NodeError::ComponentDeserialize { message, .. }) => message,
        other => panic!("{value:?} decoded to {other:?}"),
    };
    assert_eq!(
        message(&Value::Float(1.0)),
        "field 'Color' must be a 4-element color array"
    );
    assert_eq!(
        message(&Value::Array(vec![Value::Float(1.0); 3])),
        "field 'Color' must have 4 RGBA elements"
    );
    assert_eq!(
        message(&Value::Array(vec![Value::Float(1.0); 5])),
        "field 'Color' must have 4 RGBA elements"
    );
    for bad in 0..4 {
        let mut items = vec![Value::Float(1.0); 4];
        items[bad] = Value::String("red".into());
        assert_eq!(message(&Value::Array(items)), "field 'Color' must be a float");
    }
}

#[test]
fn registration_report_includes_default_and_absent_sections() {
    let clip = AssetId::new();
    let (world, entity) = world_with_sample(clip);
    let derived = DerivedProbe::node_component_registration();
    let full = registration_report(&derived, &world, entity);
    let default_body = value_report(&DerivedProbe::default_component_value())
        .lines()
        .map(|line| format!("  {line}\n"))
        .collect::<String>();
    let default_section = format!("default\n{default_body}encoded\n");
    assert!(
        full.contains(&default_section),
        "expected default section:\n{default_section}\nin report:\n{full}"
    );

    let mut without_default = derived;
    without_default.default_fn = None;
    let absent_report = registration_report(&without_default, &world, entity);
    assert!(
        absent_report.contains("default\n  absent\nencoded\n"),
        "expected absent default section in report:\n{absent_report}"
    );
}

#[test]
fn a_window_id_field_is_saved_as_its_number() {
    use acacia_core::WindowId;
    use acacia_core::engine::window_id_from_raw;

    assert_eq!(WindowId::descriptor_field_type(), desc::FieldType::U64);
    assert_eq!(WindowId::descriptor_default(), WindowId::PRIMARY);

    let encoded = window_id_from_raw(7).encode_field();
    assert_eq!(
        WindowId::decode_field("UICanvas", "TargetWindow", &encoded).unwrap(),
        window_id_from_raw(7)
    );
    assert!(WindowId::decode_field("UICanvas", "TargetWindow", &acacia_binary::Value::Integer(-1)).is_err());
}
