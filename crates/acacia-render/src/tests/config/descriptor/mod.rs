use acacia_binary::Value;
use acacia_core::{SettingField, SettingValue};

use super::*;
use crate::RenderingPath;

fn field(name: &str, kind: SettingValueKind, default: SettingValue, blend: SettingBlend) -> SettingField {
    SettingField::new(
        name.to_owned(),
        kind,
        default,
        blend,
        name.to_owned(),
        String::new(),
        None,
        Vec::new(),
        None,
        None,
        Vec::new(),
    )
    .unwrap()
}

fn glow() -> SettingSchema {
    SettingSchema::new(
        "package::glow".to_owned(),
        vec![
            field(
                "strength",
                SettingValueKind::F32,
                SettingValue::F32(1.0),
                SettingBlend::Lerp,
            ),
            field("steps", SettingValueKind::U32, SettingValue::U32(4), SettingBlend::Step),
        ],
    )
    .unwrap()
}

fn zone(fields: Vec<SettingField>) -> SettingSchema {
    SettingSchema::new("package::GlowZone".to_owned(), fields).unwrap()
}

#[test]
fn a_new_descriptor_serves_every_kind_and_path_with_no_settings() {
    let descriptor = RenderFeatureDescriptor::new("package::plain", "PlainFeatureAsset");

    assert_eq!(descriptor.id(), "package::plain");
    assert_eq!(descriptor.asset_type(), "PlainFeatureAsset");
    assert!(descriptor.serves(CameraSourceKind::Camera3D));
    assert!(descriptor.serves(CameraSourceKind::Camera2D));
    assert_eq!(descriptor.rendering_paths(), RenderingPaths::ALL);
    assert_eq!((descriptor.event(), descriptor.order()), (None, 0));
    assert_eq!(descriptor.settings_schema().type_name, "package::plain");
    assert!(descriptor.settings_schema().fields.is_empty());
    assert_eq!(descriptor.zone_override(), None);
}

#[test]
fn the_builders_set_what_the_descriptor_declares() {
    let descriptor = RenderFeatureDescriptor::new("package::glow", "GlowFeatureAsset")
        .with_kinds(&[CameraSourceKind::Camera2D])
        .with_rendering_paths(RenderingPaths::only(RenderingPath::Forward))
        .with_event(RenderPassEvent::PostProcessing)
        .with_order(250)
        .with_settings(glow());

    assert_eq!(descriptor.kinds(), [CameraSourceKind::Camera2D]);
    assert!(!descriptor.serves(CameraSourceKind::Camera3D));
    assert_eq!(
        descriptor.rendering_paths(),
        RenderingPaths::only(RenderingPath::Forward)
    );
    assert_eq!(
        (descriptor.event(), descriptor.order()),
        (Some(RenderPassEvent::PostProcessing), 250)
    );
    assert_eq!(**descriptor.settings_schema(), glow());

    let block = descriptor
        .settings_block(&Table::from([("steps".to_owned(), Value::Integer(9))]))
        .unwrap();
    assert_eq!(block.get("steps").unwrap().value, SettingValue::U32(9));
}

#[test]
fn a_zone_override_blends_only_the_settings_that_lerp() {
    let descriptor = RenderFeatureDescriptor::new("package::glow", "GlowFeatureAsset").with_settings(glow());

    let accepted = descriptor
        .clone()
        .with_zone_override(&zone(vec![
            field(
                "enabled",
                SettingValueKind::Bool,
                SettingValue::Bool(true),
                SettingBlend::Step,
            ),
            field(
                "strength",
                SettingValueKind::F32,
                SettingValue::F32(0.0),
                SettingBlend::Lerp,
            ),
        ]))
        .unwrap();
    assert_eq!(accepted.zone_override(), Some("package::GlowZone"));

    for refused in [
        field("steps", SettingValueKind::U32, SettingValue::U32(4), SettingBlend::Step),
        field(
            "radius",
            SettingValueKind::F32,
            SettingValue::F32(1.0),
            SettingBlend::Lerp,
        ),
        field(
            "strength",
            SettingValueKind::I32,
            SettingValue::I32(1),
            SettingBlend::Step,
        ),
        field(
            "enabled",
            SettingValueKind::F32,
            SettingValue::F32(1.0),
            SettingBlend::Lerp,
        ),
    ] {
        let key = refused.name.clone();
        assert_eq!(
            descriptor.clone().with_zone_override(&zone(vec![refused])),
            Err(FeatureSettingError::UnblendableOverride {
                zone: "package::GlowZone".to_owned(),
                schema: "package::glow".to_owned(),
                key,
            })
        );
    }
}
