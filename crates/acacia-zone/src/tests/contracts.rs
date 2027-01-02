use super::*;
use crate::engine::remove_zone_override;
use crate::{Zone2D, ZoneErrorCode, ZoneShape2D};
use acacia_core::engine::ToScript;
use acacia_core::{SettingBlock, SettingValue, Vector2, Vector3};
use glam::Vec2;

#[test]
fn derived_decoder_rejects_another_schema_with_the_same_field_count() {
    let value = fog(0.5);
    let original = value.encode_fields().unwrap();
    assert_eq!(Fog::decode_fields(&original).unwrap(), value);
    let values = original
        .schema()
        .fields
        .iter()
        .map(|field| original.get(&field.name).unwrap())
        .collect();
    let mut foreign_schema = original.schema().clone();
    foreign_schema.type_name = "acacia.zone.tests.ForeignFog".into();
    let foreign = SettingBlock::try_from((foreign_schema, values)).unwrap();
    let error = Fog::decode_fields(&foreign).unwrap_err();
    assert_eq!(error.code, ZoneErrorCode::SchemaConflict);
    assert_eq!(error.type_name.as_deref(), Some("acacia.zone.tests.Fog"));
}

#[test]
fn profile_rejects_foreign_world_reads_and_removals_without_mutating() {
    let first = test_registry();
    let second = test_registry();
    let own = binding::<Fog>(&first);
    let foreign = binding::<Fog>(&second);
    let mut profile = ZoneProfile::default();
    insert_zone_override(&mut profile, &own, fog(0.5)).unwrap();
    let revision = profile.snapshot_revision();
    assert_eq!(profile.get(&foreign).unwrap_err().code, ZoneErrorCode::StaleBinding);
    assert_eq!(
        remove_zone_override(&mut profile, &foreign).unwrap_err().code,
        ZoneErrorCode::StaleBinding
    );
    assert_eq!(profile.get(&own).unwrap(), Some(fog(0.5)));
    assert_eq!(profile.snapshot_revision(), revision);
}

#[test]
fn intersected_layer_mask_is_preserved_in_2d_queries() {
    let mask = ZoneLayerMask::new(0b110) & ZoneLayerMask::new(0b101);
    assert_eq!(mask, ZoneLayerMask::new(0b100));
    assert_eq!(mask & ZoneLayerMask::NONE, ZoneLayerMask::NONE);
    assert_eq!(mask & ZoneLayerMask::ALL, mask);
    let mut world = world();
    prepare_zones(&mut world);
    let query = query_zones_2d(&world, Vec2::new(1.0, 2.0), mask).unwrap();
    assert_eq!(query.layers(), mask);
    assert_eq!(query.clone().layers(), mask);
}

#[derive(Debug, Clone, PartialEq, Default, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.zone.tests.NormalizedVector", resolve_mode = Normalized)]
struct NormalizedVector {
    #[zone_field(blend = Lerp)]
    scalar: SettingOverride<f32>,
    #[zone_field(blend = Lerp)]
    vector: SettingOverride<Vector3>,
}

#[test]
fn normalized_vectors_share_weight_with_a_nonzero_base() {
    let mut world = world();
    let registry = world.resource::<ZoneOverrideRegistry>().clone();
    let batch = registry.begin_registration("normalized-vector-tests").unwrap();
    let binding = batch.register::<NormalizedVector>().unwrap();
    batch.commit().unwrap();
    for (scalar, vector) in [(4.0, Vec3::new(4.0, 8.0, 12.0)), (12.0, Vec3::new(12.0, 16.0, 20.0))] {
        let value = NormalizedVector {
            scalar: SettingOverride::set(scalar),
            vector: SettingOverride::set(vector.to_script()),
        };
        let profile = profile_of(&binding, value);
        spawn(
            &mut world,
            Zone3D {
                weight: 0.25,
                profile: loaded(profile),
                ..Zone3D::default()
            },
            None,
        );
    }
    prepare_zones(&mut world);
    let base = NormalizedVector {
        scalar: SettingOverride::inherit(8.0),
        vector: SettingOverride::inherit(Vector3::new(8.0, 4.0, 0.0)),
    };
    let resolved = evaluate_zones_3d(&world, Vec3::ZERO, ZoneLayerMask::ALL, &binding, base).unwrap();
    assert_eq!(resolved.scalar, SettingOverride::inherit(8.0));
    assert_eq!(resolved.vector, SettingOverride::inherit(Vector3::splat(8.0)));
}

#[test]
fn vector2_lerp_preserves_both_endpoints_and_the_weighted_interior() {
    let source = SettingValue::Vector2(Vector2::new(10.0, 4.0));
    for (factor, expected) in [
        (0.0, Vec2::new(2.0, -4.0)),
        (0.25, Vec2::new(4.0, -2.0)),
        (1.0, Vec2::new(10.0, 4.0)),
    ] {
        let mut value = SettingValue::Vector2(Vector2::new(2.0, -4.0));
        value.lerp_in_place(&source, factor);
        assert_eq!(value, SettingValue::Vector2(expected.to_script()));
    }
}

#[test]
fn invalid_2d_shape_errors_identify_the_component_and_preserve_detail() {
    let shape = ZoneShape2D::Rect { size: Vector2::ZERO };
    let shape_error = shape.validate().unwrap_err();
    let error = Zone2D {
        shape,
        ..Zone2D::default()
    }
    .validate()
    .unwrap_err();
    assert_eq!(error.code, ZoneErrorCode::InvalidShape);
    assert_eq!(error.type_name.as_deref(), Some("Zone2D"));
    assert_eq!(error.field, shape_error.field);
    assert_eq!(error.message, shape_error.message);
}

#[test]
fn zone_setters_refuse_bad_values_and_keep_the_old_ones() {
    let mut flat = Zone2D::default().with_weight(0.25).unwrap();
    for weight in [-0.01, 1.01, f32::NAN] {
        assert_eq!(
            flat.set_weight(weight).unwrap_err().code,
            ZoneErrorCode::InvalidValue,
            "{weight}"
        );
    }
    assert_eq!(flat.weight(), 0.25);
    for distance in [-1.0, f32::INFINITY] {
        assert!(flat.set_blend_distance(distance).is_err(), "{distance}");
    }
    assert_eq!(flat.blend_distance(), 0.0);
    assert!(flat.set_shape(ZoneShape2D::circle(0.0)).is_err());
    assert!(flat.set_shape(ZoneShape2D::rect(Vector2::new(-1.0, 1.0))).is_err());
    assert!(
        flat.set_shape(ZoneShape2D::polygon([Vector2::ZERO, Vector2::ONE]))
            .is_err()
    );
    assert_eq!(*flat.shape(), ZoneShape2D::Global);
    flat.set_shape(ZoneShape2D::capsule(0.5, 1.0)).unwrap();
    assert_eq!(*flat.shape(), ZoneShape2D::capsule(0.5, 1.0));

    let mut solid = Zone3D::default();
    for shape in [
        ZoneShape3D::cuboid(Vector3::new(1.0, 0.0, 1.0)),
        ZoneShape3D::sphere(f32::NAN),
        ZoneShape3D::capsule(-1.0, 1.0),
        ZoneShape3D::cylinder(1.0, f32::INFINITY),
        ZoneShape3D::convex_hull([Vector3::ZERO, Vector3::ONE]),
    ] {
        assert!(solid.set_shape(shape.clone()).is_err(), "{shape:?}");
    }
    assert_eq!(*solid.shape(), ZoneShape3D::Global);
    assert_eq!(solid.layers(), ZoneLayerMask::DEFAULT);
}
