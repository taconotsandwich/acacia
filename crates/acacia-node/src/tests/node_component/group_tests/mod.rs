//! `#[node_component(group = ...)]`: one struct field over several authored
//! keys.
//!
//! The probe covers both shapes the hand-written descriptors use — a fixed
//! fan-out whose keys are the field's name plus a component suffix, and a
//! tagged enum whose per-variant keys are present only when that variant is —
//! and checks them the way a migration does: against a hand-written
//! registration of the same component.

use alloc::sync::Arc;

use acacia_api_desc as desc;
use acacia_binary::{Table, Value};
use acacia_core::ComponentTypeId;
use acacia_ecs::World;

use super::equivalence::{assert_registrations_equivalent, descriptor_report, value_report};
use super::{DescriptorField, DescriptorFieldGroup, NodeComponent, group_key};
use crate::error::NodeError;
use crate::registry::NodeComponentDescriptor;

const KEY: &str = "acacia.test.GroupProbe";

/// A tint over three suffixed scalars. The adapter is a separate type from the
/// array so the same `[f32; 3]` can fan out under other names and other
/// defaults in another component.
struct TintKeys;

const CHANNELS: [&str; 3] = ["R", "G", "B"];
const TINT_DEFAULTS: [f32; 3] = [1.0, 1.0, 0.5];

impl DescriptorFieldGroup for TintKeys {
    type Value = [f32; 3];

    fn group_fields(field: &str, _display: &str) -> Vec<desc::FieldDescriptor> {
        CHANNELS
            .into_iter()
            .map(|channel| {
                desc::field_descriptor!(
                    format!("{field}{channel}"),
                    format!("{_display} {channel}"),
                    desc::FieldType::F32,
                )
            })
            .collect()
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        for (channel, component) in CHANNELS.into_iter().zip(value) {
            table.insert(format!("{field}{channel}"), component.encode_field());
        }
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        Ok([
            group_key(component, &format!("{field}R"), table, TINT_DEFAULTS[0])?,
            group_key(component, &format!("{field}G"), table, TINT_DEFAULTS[1])?,
            group_key(component, &format!("{field}B"), table, TINT_DEFAULTS[2])?,
        ])
    }
}

/// A falloff over a type tag plus the one key its curved variant carries.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Falloff {
    Linear,
    Curved { exponent: f32 },
}

impl DescriptorFieldGroup for Falloff {
    type Value = Self;

    fn group_fields(field: &str, _display: &str) -> Vec<desc::FieldDescriptor> {
        vec![
            desc::field_descriptor!(
                format!("{field}Type"),
                _display.to_string(),
                desc::enum_field_type!(vec!["Linear".to_string(), "Curved".to_string()]),
            ),
            desc::field_descriptor!("Exponent", "Exponent", desc::FieldType::F32),
        ]
    }

    fn encode_group(value: &Self, field: &str, table: &mut Table) {
        let tag = format!("{field}Type");
        match *value {
            Self::Linear => {
                table.insert(tag, Value::String("Linear".to_string()));
            }
            Self::Curved { exponent } => {
                table.insert("Exponent".to_string(), exponent.encode_field());
                table.insert(tag, Value::String("Curved".to_string()));
            }
        }
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self, NodeError> {
        let exponent: f32 = group_key(component, "Exponent", table, 2.0)?;
        let tag = format!("{field}Type");
        let kind: String = group_key(component, &tag, table, "Linear".to_string())?;
        match kind.as_str() {
            "Linear" => Ok(Self::Linear),
            "Curved" => Ok(Self::Curved { exponent }),
            other => Err(super::field_error(
                component,
                &tag,
                format!("has invalid value '{other}'"),
            )),
        }
    }
}

#[derive(Debug, Clone, PartialEq, crate::NodeComponent, acacia_ecs::Component)]
#[node_component(
    key = "acacia.test.GroupProbe",
    name = "GroupProbe",
    category = Core
)]
struct GroupProbe {
    #[node_component(rename = "Tint", group = TintKeys)]
    tint: [f32; 3],
    #[node_component(rename = "Falloff", group = Falloff)]
    falloff: Falloff,
    #[node_component(rename = "Enabled", default = true)]
    enabled: bool,
}

impl GroupProbe {
    fn sample() -> Self {
        Self {
            tint: [0.25, 0.5, 0.75],
            falloff: Falloff::Curved { exponent: 3.0 },
            enabled: false,
        }
    }
}

/// The same registration written the way the tree writes them today.
fn hand_written_registration() -> NodeComponentDescriptor {
    let deserialize_fn: crate::registry::DeserializeFn = Arc::new(|world, entity, value| {
        let table = super::expect_table(value, "GroupProbe")?;
        let tint = [
            match table.get("TintR") {
                Some(value) => f32::decode_field("GroupProbe", "TintR", value)?,
                None => 1.0,
            },
            match table.get("TintG") {
                Some(value) => f32::decode_field("GroupProbe", "TintG", value)?,
                None => 1.0,
            },
            match table.get("TintB") {
                Some(value) => f32::decode_field("GroupProbe", "TintB", value)?,
                None => 0.5,
            },
        ];
        let exponent = match table.get("Exponent") {
            Some(value) => f32::decode_field("GroupProbe", "Exponent", value)?,
            None => 2.0,
        };
        let falloff = match table.get("FalloffType") {
            Some(value) => match String::decode_field("GroupProbe", "FalloffType", value)?.as_str()
            {
                "Linear" => Falloff::Linear,
                "Curved" => Falloff::Curved { exponent },
                other => {
                    return Err(super::field_error(
                        "GroupProbe",
                        "FalloffType",
                        format!("has invalid value '{other}'"),
                    ));
                }
            },
            None => Falloff::Linear,
        };
        let enabled = match table.get("Enabled") {
            Some(value) => bool::decode_field("GroupProbe", "Enabled", value)?,
            None => true,
        };
        world.add_component(
            entity,
            GroupProbe {
                tint,
                falloff,
                enabled,
            },
        );
        Ok(())
    });

    let mut component_descriptor = desc::component_descriptor!(
        desc::DescriptorKey::new(KEY).unwrap(),
        "GroupProbe",
        "Group Probe",
        desc::ComponentCategory::Core,
        desc::ComponentClassification::authoring(),
        desc::ComponentDimension::Any,
    );
    for (name, display) in [
        ("TintR", "Tint R"),
        ("TintG", "Tint G"),
        ("TintB", "Tint B"),
    ] {
        component_descriptor.fields.push(desc::field_descriptor!(
            name,
            display,
            desc::FieldType::F32
        ));
    }
    component_descriptor.fields.push(desc::field_descriptor!(
        "FalloffType",
        "Falloff",
        desc::enum_field_type!(vec!["Linear".to_string(), "Curved".to_string()]),
    ));
    component_descriptor.fields.push(desc::field_descriptor!(
        "Exponent",
        "Exponent",
        desc::FieldType::F32,
    ));
    component_descriptor.fields.push(desc::field_descriptor!(
        "Enabled",
        "Enabled",
        desc::FieldType::Bool,
    ));

    let serialize_fn: crate::registry::SerializeFn = Arc::new(|world, entity| {
        let Some(probe) = world.get_component::<GroupProbe>(entity) else {
            return Ok(None);
        };
        let mut table = Table::new();
        for (channel, component) in CHANNELS.into_iter().zip(&probe.tint) {
            table.insert(format!("Tint{channel}"), Value::Float(*component as f64));
        }
        match probe.falloff {
            Falloff::Linear => {
                table.insert("FalloffType".to_string(), Value::String("Linear".into()));
            }
            Falloff::Curved { exponent } => {
                table.insert("Exponent".to_string(), Value::Float(exponent as f64));
                table.insert("FalloffType".to_string(), Value::String("Curved".into()));
            }
        }
        table.insert("Enabled".to_string(), Value::Boolean(probe.enabled));
        Ok(Some(Value::Table(table)))
    });
    let default_fn: crate::registry::DefaultFn = Arc::new(|| {
        let mut table = Table::new();
        for (channel, component) in CHANNELS.into_iter().zip(&TINT_DEFAULTS) {
            table.insert(format!("Tint{channel}"), Value::Float(*component as f64));
        }
        table.insert("FalloffType".to_string(), Value::String("Linear".into()));
        table.insert("Enabled".to_string(), Value::Boolean(true));
        Ok(Value::Table(table))
    });

    NodeComponentDescriptor::with_component_descriptor(
        "GroupProbe",
        component_descriptor,
        ComponentTypeId::of::<GroupProbe>(),
        deserialize_fn,
        Vec::new(),
    )
    .with_authoring(serialize_fn, Some(default_fn))
}

#[test]
fn derived_group_registration_matches_the_hand_written_one() {
    let mut world = World::new();
    world.register_component::<GroupProbe>("GroupProbe");
    let curved = world.spawn();
    world.add_component(curved, GroupProbe::sample());
    let linear = world.spawn();
    world.add_component(
        linear,
        GroupProbe {
            falloff: Falloff::Linear,
            ..GroupProbe::sample()
        },
    );

    let hand_written = hand_written_registration();
    let derived = GroupProbe::node_component_registration();
    assert_registrations_equivalent(&hand_written, &derived, &mut world, curved);
    assert_registrations_equivalent(&hand_written, &derived, &mut world, linear);
}

#[test]
fn a_group_field_occupies_every_key_it_declares_in_declaration_order() {
    let descriptor = GroupProbe::component_descriptor();
    let names: Vec<&str> = descriptor
        .fields
        .iter()
        .map(|field| field.name.as_str())
        .collect();
    assert_eq!(
        names,
        [
            "TintR",
            "TintG",
            "TintB",
            "FalloffType",
            "Exponent",
            "Enabled"
        ]
    );

    let displays: Vec<&str> = descriptor
        .fields
        .iter()
        .map(|field| field.display_name.as_str())
        .collect();
    assert_eq!(
        displays,
        [
            "Tint R", "Tint G", "Tint B", "Falloff", "Exponent", "Enabled"
        ]
    );

    let key = desc::DescriptorKey::new(KEY).unwrap();
    let report = descriptor_report(&descriptor);
    for field in names {
        let id = desc::FieldId::from_component_field(&key, field);
        assert!(
            report.contains(&id.to_string()),
            "field '{field}' id is missing from the report"
        );
    }
}

#[test]
fn a_variant_key_is_absent_from_the_table_when_its_variant_is_absent() {
    let curved = GroupProbe::sample().encode_component();
    let curved = curved.as_table().unwrap();
    assert_eq!(
        curved.get("Exponent").and_then(Value::as_float),
        Some(3.0),
        "the curved variant carries its exponent"
    );

    let linear = GroupProbe {
        falloff: Falloff::Linear,
        ..GroupProbe::sample()
    }
    .encode_component();
    let linear = linear.as_table().unwrap();
    assert!(
        !linear.contains_key("Exponent"),
        "the linear variant leaves the exponent key out entirely"
    );
    assert_eq!(
        linear.get("FalloffType").and_then(Value::as_str),
        Some("Linear")
    );
}

#[test]
fn every_key_of_a_group_falls_back_to_its_own_default() {
    let empty = Value::Table(Table::new());
    let decoded = GroupProbe::decode_component(&empty).unwrap();
    assert_eq!(decoded.tint, TINT_DEFAULTS);
    assert_eq!(decoded.falloff, Falloff::Linear);
    assert!(decoded.enabled);

    let mut partial = Table::new();
    partial.insert("TintG".to_string(), Value::Float(0.25));
    let decoded = GroupProbe::decode_component(&Value::Table(partial)).unwrap();
    assert_eq!(decoded.tint, [1.0, 0.25, 0.5]);
}

#[test]
fn the_authored_default_carries_only_the_keys_the_default_value_encodes() {
    assert_eq!(
        value_report(&GroupProbe::default_component_value()),
        "\
table
  Enabled = bool true
  FalloffType = string \"Linear\"
  TintB = float 0.5
  TintG = float 1.0
  TintR = float 1.0
"
    );
}

#[test]
fn a_group_reports_decode_diagnostics_against_the_key_that_failed() {
    let mut table = Table::new();
    table.insert("TintG".to_string(), Value::Boolean(true));
    let error = GroupProbe::decode_component(&Value::Table(table)).unwrap_err();
    assert_eq!(
        error.to_string(),
        "component deserialization error: GroupProbe: field 'TintG' must be a float"
    );

    let mut table = Table::new();
    table.insert(
        "FalloffType".to_string(),
        Value::String("Exponential".to_string()),
    );
    let error = GroupProbe::decode_component(&Value::Table(table)).unwrap_err();
    assert_eq!(
        error.to_string(),
        "component deserialization error: GroupProbe: field 'FalloffType' has invalid value 'Exponential'"
    );
}
