use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;

use glam::Vec2;

use super::*;
use crate::AssetId;

fn field(name: &str, kind: SettingValueKind, default: SettingValue, blend: SettingBlend) -> SettingField {
    SettingField {
        name: name.to_string(),
        value_kind: kind,
        default_value: default,
        blend,
        label: name.to_string(),
        units: String::new(),
        range: None,
        enum_values: Vec::new(),
        asset_type: None,
        name_scope: None,
        former_names: Vec::new(),
    }
}

fn float(name: &str) -> SettingField {
    field(name, SettingValueKind::F32, SettingValue::F32(0.0), SettingBlend::Lerp)
}

fn flag(name: &str) -> SettingField {
    field(
        name,
        SettingValueKind::Bool,
        SettingValue::Bool(false),
        SettingBlend::Step,
    )
}

fn check(field: SettingField) -> Result<SettingSchema, SettingError> {
    SettingSchema::new("a".into(), vec![field])
}

fn fog() -> SettingSchema {
    SettingSchema::new(
        "acacia.tests.Fog".into(),
        vec![float("density"), float("color"), flag("enabled")],
    )
    .unwrap()
}

#[test]
fn schema_rejects_duplicate_fields_invalid_blends_and_missing_name_scopes() {
    let mut schema = fog();
    schema.fields.push(schema.fields[0].clone());
    assert_eq!(schema.validate().unwrap_err().code, SettingErrorCode::InvalidSchema);
    let mut schema = fog();
    schema.fields[2].blend = SettingBlend::Lerp;
    assert_eq!(schema.validate().unwrap_err().code, SettingErrorCode::InvalidSchema);
    let mut schema = fog();
    schema.fields[0].value_kind = SettingValueKind::NameReference;
    schema.fields[0].blend = SettingBlend::Step;
    schema.fields[0].default_value = SettingValue::NameReference(String::new());
    assert_eq!(schema.validate().unwrap_err().code, SettingErrorCode::InvalidSchema);
    let mut schema = fog();
    schema.fields[0].value_kind = SettingValueKind::AssetReference;
    schema.fields[0].blend = SettingBlend::Step;
    schema.fields[0].default_value = SettingValue::AssetReference(AssetId::NIL);
    assert_eq!(schema.validate().unwrap_err().code, SettingErrorCode::InvalidSchema);
}

#[test]
fn schema_needs_a_type_name_and_canonical_field_names() {
    assert!(SettingSchema::new("  ".into(), vec![]).is_err());
    assert!(SettingSchema::new("a".into(), vec![float("Density")]).is_err());
    assert!(SettingSchema::new("a".into(), vec![float("")]).is_err());
    assert!(SettingSchema::new("a".into(), vec![float("density_2")]).is_ok());
}

#[test]
fn ranges_must_be_ordered_and_finite_and_apply_to_numeric_kinds() {
    assert!(SettingRange::new(Some(1.0), Some(0.0)).is_err());
    assert!(SettingRange::new(Some(f64::NAN), None).is_err());
    assert!(SettingRange::new(None, Some(f64::INFINITY)).is_err());
    let range = SettingRange::new(Some(0.0), Some(1.0)).unwrap();
    let mut density = float("density");
    density.range = Some(range);
    density.default_value = SettingValue::F32(2.0);
    assert_eq!(check(density).unwrap_err().code, SettingErrorCode::InvalidSchema);
    let mut named = flag("enabled");
    named.range = Some(range);
    assert!(check(named).is_err());
}

#[test]
fn enum_domains_are_unique_and_only_enum_fields_have_one() {
    let mut mode = field(
        "mode",
        SettingValueKind::Enum,
        SettingValue::Enum(0),
        SettingBlend::Step,
    );
    mode.enum_values = vec![SettingEnumValue::new("Off", 0), SettingEnumValue::new("High", 2)];
    assert!(check(mode.clone()).is_ok());
    mode.enum_values.push(SettingEnumValue::new("Off", 3));
    assert!(check(mode).is_err());
    let mut plain = float("density");
    plain.enum_values = vec![SettingEnumValue::new("Off", 0)];
    assert!(check(plain).is_err());
}

#[test]
fn values_are_checked_against_kind_range_and_enum_domain() {
    let mut density = float("density");
    density.range = Some(SettingRange::new(Some(0.0), Some(1.0)).unwrap());
    assert!(density.validate_value(&SettingValue::F32(0.5)).is_ok());
    for bad in [
        SettingValue::F32(f32::NAN),
        SettingValue::F32(2.0),
        SettingValue::Bool(true),
    ] {
        assert_eq!(
            density.validate_value(&bad).unwrap_err().code,
            SettingErrorCode::InvalidValue
        );
    }
    let tint = field(
        "tint",
        SettingValueKind::Color,
        SettingValue::Color(crate::Color::new(0.0, 0.0, 0.0, 1.0)),
        SettingBlend::Lerp,
    );
    let hot = SettingValue::Color(crate::Color::new(1.2, 0.0, 0.0, 1.0));
    assert_eq!(
        tint.validate_value(&hot).unwrap_err().code,
        SettingErrorCode::InvalidValue
    );
    let mut mode = field(
        "mode",
        SettingValueKind::Enum,
        SettingValue::Enum(0),
        SettingBlend::Step,
    );
    mode.enum_values = vec![SettingEnumValue::new("Off", 0)];
    assert_eq!(
        mode.validate_value(&SettingValue::Enum(99)).unwrap_err().code,
        SettingErrorCode::InvalidValue
    );
}

#[test]
fn conversions_round_trip_and_refuse_other_kinds() {
    assert_eq!(SettingValue::from(2.5_f32), SettingValue::F32(2.5));
    assert_eq!(f32::try_from(SettingValue::F32(2.5)).unwrap(), 2.5);
    assert_eq!(
        f32::try_from(SettingValue::Bool(true)).unwrap_err().code,
        SettingErrorCode::InvalidValue
    );
    assert_eq!(
        SettingValue::from("a".to_string()).kind(),
        SettingValueKind::NameReference
    );
}

#[test]
fn vector2_lerp_preserves_both_endpoints_and_the_weighted_interior() {
    let source = SettingValue::Vec2(Vec2::new(10.0, 4.0));
    for (factor, expected) in [
        (0.0, Vec2::new(2.0, -4.0)),
        (0.25, Vec2::new(4.0, -2.0)),
        (1.0, Vec2::new(10.0, 4.0)),
    ] {
        let mut value = SettingValue::Vec2(Vec2::new(2.0, -4.0));
        value.lerp_in_place(&source, factor);
        assert_eq!(value, SettingValue::Vec2(expected));
    }
}

#[test]
fn override_constructors_set_the_flag() {
    assert_eq!(
        SettingOverride::inherit(1),
        SettingOverride {
            overrides: false,
            value: 1
        }
    );
    assert_eq!(
        SettingOverride::set(1),
        SettingOverride {
            overrides: true,
            value: 1
        }
    );
}

#[test]
fn block_starts_at_defaults_and_rejects_invalid_edits_atomically() {
    let mut block = SettingBlock::new(Arc::new(fog())).unwrap();
    assert!(block.values().iter().all(|v| !v.overrides));
    let before = block.clone();
    let error = block
        .set("density", SettingOverride::set(SettingValue::F32(f32::NAN)))
        .unwrap_err();
    assert_eq!(error.code, SettingErrorCode::InvalidValue);
    assert_eq!(error.type_name.as_deref(), Some("acacia.tests.Fog"));
    assert_eq!(block, before);
    block
        .set("density", SettingOverride::set(SettingValue::F32(0.5)))
        .unwrap();
    assert_eq!(
        block.get("density").unwrap(),
        SettingOverride::set(SettingValue::F32(0.5))
    );
    assert_eq!(block.get("missing").unwrap_err().code, SettingErrorCode::UnknownField);
}

#[test]
fn block_from_values_needs_one_valid_value_per_field() {
    let schema = fog();
    let values: Vec<_> = schema
        .fields
        .iter()
        .map(|f| SettingOverride::inherit(f.default_value.clone()))
        .collect();
    assert!(SettingBlock::try_from((schema.clone(), values.clone())).is_ok());
    assert_eq!(
        SettingBlock::try_from((schema.clone(), values[1..].to_vec()))
            .unwrap_err()
            .code,
        SettingErrorCode::InvalidValue
    );
    let mut wrong = values;
    wrong[2] = SettingOverride::set(SettingValue::F32(1.0));
    assert_eq!(
        SettingBlock::try_from((schema, wrong)).unwrap_err().code,
        SettingErrorCode::InvalidValue
    );
}

fn renamed() -> SettingSchema {
    let mut density = float("density");
    density.former_names = vec!["thickness".into(), "haze".into()];
    SettingSchema::new("acacia.tests.Fog".into(), vec![density, flag("enabled")]).unwrap()
}

#[test]
fn a_field_reads_by_its_current_or_a_former_name() {
    let schema = renamed();
    assert_eq!(schema.field_index("density"), Some(0));
    assert_eq!(schema.field_index("thickness"), Some(0));
    assert_eq!(schema.field_index("haze"), Some(0));
    assert_eq!(schema.field_index("enabled"), Some(1));
    assert_eq!(schema.field_index("missing"), None);
    let mut block = SettingBlock::new(Arc::new(schema)).unwrap();
    block
        .set("thickness", SettingOverride::set(SettingValue::F32(0.5)))
        .unwrap();
    assert_eq!(
        block.get("density").unwrap(),
        SettingOverride::set(SettingValue::F32(0.5))
    );
    assert_eq!(block.get("haze").unwrap(), SettingOverride::set(SettingValue::F32(0.5)));
}

#[test]
fn a_name_that_is_current_and_former_is_a_schema_error() {
    let mut own = float("density");
    own.former_names = vec!["density".into()];
    assert_eq!(
        SettingSchema::new("a".into(), vec![own]).unwrap_err().code,
        SettingErrorCode::InvalidSchema
    );
    let mut other = float("density");
    other.former_names = vec!["enabled".into()];
    assert_eq!(
        SettingSchema::new("a".into(), vec![other, flag("enabled")])
            .unwrap_err()
            .code,
        SettingErrorCode::InvalidSchema
    );
}

#[test]
fn a_former_name_on_two_fields_or_twice_on_one_is_a_schema_error() {
    let mut first = float("density");
    first.former_names = vec!["haze".into()];
    let mut second = float("height");
    second.former_names = vec!["haze".into()];
    assert!(SettingSchema::new("a".into(), vec![first, second]).is_err());
    let mut twice = float("density");
    twice.former_names = vec!["haze".into(), "haze".into()];
    assert!(SettingSchema::new("a".into(), vec![twice]).is_err());
    let mut bad = float("density");
    bad.former_names = vec!["Haze".into()];
    assert!(SettingSchema::new("a".into(), vec![bad]).is_err());
}
