use super::*;
use acacia_core::Vector4;
use acacia_core::engine::ToScript;

fn sphere(radius: f32, blend_distance: f32, density: f32) -> Zone3D {
    Zone3D {
        blend_distance,
        ..zone(ZoneShape3D::Sphere { radius }, profile(fog(density)))
    }
}

fn cube(size: Vec3, blend_distance: f32, density: f32) -> Zone3D {
    Zone3D {
        blend_distance,
        ..zone(ZoneShape3D::Box { size: size.to_script() }, profile(fog(density)))
    }
}

#[test]
fn global_zone_applies_everywhere() {
    let mut world = world();
    spawn(&mut world, global(1.0), None);

    assert_eq!(evaluate(&mut world, Vec3::ZERO), fog_result(1.0, Vec3::ONE, true));
    assert_eq!(density_at(&mut world, Vec3::new(1.0e4, -3.0, 7.0)), 1.0);
}

#[test]
fn box_zone_applies_inside_and_not_outside() {
    let mut world = world();
    spawn(
        &mut world,
        cube(Vec3::splat(2.0), 0.0, 1.0),
        Some(transform(Vec3::new(10.0, 0.0, 0.0))),
    );

    assert_eq!(density_at(&mut world, Vec3::new(10.5, 0.9, -0.9)), 1.0);
    assert_eq!(density_at(&mut world, Vec3::new(11.0, 0.0, 0.0)), 1.0, "on the face");
    assert_eq!(density_at(&mut world, Vec3::new(11.5, 0.0, 0.0)), 0.0);
    assert_eq!(density_at(&mut world, Vec3::ZERO), 0.0);
}

#[test]
fn box_zone_follows_rotation_and_scale() {
    let mut world = world();
    spawn(
        &mut world,
        cube(Vec3::new(4.0, 1.0, 1.0), 0.0, 1.0),
        Some(acacia_ecs::engine::world_transform_3d(
            Vec3::ZERO,
            Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
            Vec3::new(1.0, 1.0, 3.0),
        )),
    );

    // The long local X axis now runs along world Z, and the local Z scale of
    // 3 widens the box along world X to 3.
    assert_eq!(density_at(&mut world, Vec3::new(0.0, 0.0, 1.9)), 1.0);
    assert_eq!(density_at(&mut world, Vec3::new(1.4, 0.0, 0.0)), 1.0);
    assert_eq!(density_at(&mut world, Vec3::new(0.0, 0.0, 2.1)), 0.0);
    assert_eq!(density_at(&mut world, Vec3::new(1.6, 0.0, 0.0)), 0.0);
}

#[test]
fn sphere_zone_applies_inside_and_not_outside_scaled_by_largest_axis() {
    let mut world = world();
    spawn(
        &mut world,
        sphere(1.0, 0.0, 1.0),
        Some(acacia_ecs::engine::world_transform_3d(
            Vec3::new(0.0, 0.0, 10.0),
            glam::Quat::IDENTITY,
            Vec3::new(1.0, 2.0, 1.0),
        )),
    );

    assert_eq!(density_at(&mut world, Vec3::new(0.0, 0.0, 10.0)), 1.0);
    assert_eq!(density_at(&mut world, Vec3::new(1.9, 0.0, 10.0)), 1.0);
    assert_eq!(density_at(&mut world, Vec3::new(2.1, 0.0, 10.0)), 0.0);
    assert_eq!(density_at(&mut world, Vec3::ZERO), 0.0);
}

#[test]
fn blend_distance_fades_the_zone_out_to_its_edge() {
    let mut world = world();
    spawn(&mut world, sphere(1.0, 2.0, 1.0), Some(transform(Vec3::ZERO)));

    assert_eq!(density_at(&mut world, Vec3::new(0.5, 0.0, 0.0)), 1.0, "inside");
    assert_eq!(density_at(&mut world, Vec3::new(1.0, 0.0, 0.0)), 1.0, "surface");
    assert_eq!(density_at(&mut world, Vec3::new(2.0, 0.0, 0.0)), 0.5, "halfway");
    assert_eq!(density_at(&mut world, Vec3::new(2.5, 0.0, 0.0)), 0.25);
    assert_eq!(density_at(&mut world, Vec3::new(3.0, 0.0, 0.0)), 0.0, "blend edge");
    assert_eq!(density_at(&mut world, Vec3::new(9.0, 0.0, 0.0)), 0.0, "beyond");
}

/// A falloff that holds most of the weight through the first half of the
/// band, then drops away.
fn shoulder() -> Curve<f32> {
    Curve::from_pairs([(0.0, 1.0), (0.5, 0.75), (1.0, 0.0)]).unwrap()
}

#[test]
fn a_falloff_curve_shapes_the_fade_across_the_blend_band() {
    let mut world = world();
    let zone = sphere(1.0, 2.0, 1.0).with_falloff(Some(shoulder())).unwrap();
    spawn(&mut world, zone, Some(transform(Vec3::ZERO)));

    assert_eq!(density_at(&mut world, Vec3::new(0.5, 0.0, 0.0)), 1.0, "inside");
    assert_eq!(density_at(&mut world, Vec3::new(1.5, 0.0, 0.0)), 0.875, "a quarter in");
    assert_eq!(density_at(&mut world, Vec3::new(2.0, 0.0, 0.0)), 0.75, "halfway");
    assert_eq!(density_at(&mut world, Vec3::new(2.5, 0.0, 0.0)), 0.375);
    assert_eq!(density_at(&mut world, Vec3::new(3.0, 0.0, 0.0)), 0.0, "blend edge");
    assert_eq!(density_at(&mut world, Vec3::new(9.0, 0.0, 0.0)), 0.0, "beyond");
}

#[test]
fn a_falloff_curve_is_clamped_to_the_unit_interval_and_scaled_by_weight() {
    let mut world = world();
    let overshoot = Curve::from_pairs([(0.0, 2.0), (0.5, -1.0), (1.0, 0.0)]).unwrap();
    let zone = Zone3D {
        weight: 0.5,
        ..sphere(1.0, 2.0, 1.0).with_falloff(Some(overshoot)).unwrap()
    };
    spawn(&mut world, zone, Some(transform(Vec3::ZERO)));

    assert_eq!(density_at(&mut world, Vec3::new(1.0, 0.0, 0.0)), 0.5, "surface");
    assert_eq!(density_at(&mut world, Vec3::new(1.25, 0.0, 0.0)), 0.5, "above one");
    assert_eq!(density_at(&mut world, Vec3::new(2.0, 0.0, 0.0)), 0.0, "below zero");
}

#[test]
fn a_falloff_that_is_not_normalized_fades_linearly_and_fails_validation() {
    let mut world = world();
    let stretched = Curve::from_pairs([(0.0, 1.0), (2.0, 1.0)]).unwrap();
    let error = sphere(1.0, 2.0, 1.0).with_falloff(Some(stretched.clone())).unwrap_err();
    assert_eq!(error.field.as_deref(), Some("falloff"));
    let zone = Zone3D {
        falloff: Some(stretched),
        ..sphere(1.0, 2.0, 1.0)
    };
    let error = zone.validate().unwrap_err();
    assert_eq!(error.code, crate::ZoneErrorCode::InvalidValue);
    assert_eq!(error.field.as_deref(), Some("falloff"));
    spawn(&mut world, zone, Some(transform(Vec3::ZERO)));

    assert_eq!(density_at(&mut world, Vec3::new(2.0, 0.0, 0.0)), 0.5, "linear halfway");
    assert!(
        sphere(1.0, 2.0, 1.0)
            .with_falloff(Some(shoulder()))
            .unwrap()
            .validate()
            .is_ok()
    );
}

#[test]
fn a_hit_reports_the_factor_its_falloff_gives() {
    let mut world = world();
    let near = spawn(
        &mut world,
        sphere(1.0, 2.0, 1.0).with_falloff(Some(shoulder())).unwrap(),
        Some(transform(Vec3::ZERO)),
    );
    prepare_zones(&mut world);

    let query = query_zones_3d(&world, Vec3::new(2.0, 0.0, 0.0), ZoneLayerMask::ALL).unwrap();
    let hits: Vec<(Entity, f32)> = query.hits().map(|hit| (hit.entity, hit.factor)).collect();
    assert_eq!(hits, [(near, 0.75)]);
}

#[test]
fn box_blend_measures_distance_to_the_nearest_point_of_the_box() {
    let mut world = world();
    spawn(
        &mut world,
        cube(Vec3::splat(2.0), 1.0, 1.0),
        Some(transform(Vec3::ZERO)),
    );

    assert_eq!(density_at(&mut world, Vec3::new(1.5, 0.0, 0.0)), 0.5);
    assert_eq!(density_at(&mut world, Vec3::new(0.0, -1.25, 0.0)), 0.75);
    // Past the corner the distance is diagonal: sqrt(2) > 1.
    assert_eq!(density_at(&mut world, Vec3::new(2.0, 2.0, 0.0)), 0.0);
}

#[test]
fn zero_blend_distance_is_a_hard_edge() {
    let mut world = world();
    spawn(&mut world, sphere(1.0, 0.0, 1.0), Some(transform(Vec3::ZERO)));

    assert_eq!(density_at(&mut world, Vec3::new(1.0, 0.0, 0.0)), 1.0);
    assert_eq!(density_at(&mut world, Vec3::new(1.001, 0.0, 0.0)), 0.0);
}

#[test]
fn zones_apply_in_ascending_priority() {
    let mut world = world();
    spawn(
        &mut world,
        Zone3D {
            priority: 5,
            ..global(0.25)
        },
        None,
    );
    spawn(
        &mut world,
        Zone3D {
            priority: 1,
            ..global(0.75)
        },
        None,
    );

    assert_eq!(
        density_at(&mut world, Vec3::ZERO),
        0.25,
        "the higher priority applies last"
    );

    // A half-weight zone on top lerps halfway from what is below it.
    spawn(
        &mut world,
        Zone3D {
            priority: 9,
            weight: 0.5,
            ..global(0.75)
        },
        None,
    );
    assert_eq!(density_at(&mut world, Vec3::ZERO), 0.5);
}

#[test]
fn priority_ties_apply_global_zones_first() {
    let mut world = world();
    spawn(
        &mut world,
        cube(Vec3::splat(2.0), 0.0, 0.3),
        Some(transform(Vec3::ZERO)),
    );
    spawn(&mut world, global(0.9), None);

    assert_eq!(
        density_at(&mut world, Vec3::ZERO),
        0.3,
        "the box applies after the global zone"
    );
    assert_eq!(density_at(&mut world, Vec3::splat(5.0)), 0.9);
}

#[test]
fn priority_ties_between_global_zones_apply_in_entity_order() {
    let mut world = world();
    let first = world.spawn();
    let second = world.spawn();
    assert!(first < second);
    // The second entity's archetype is created first, so the query visits it
    // before the first entity: the order must come from the sort.
    set_zone(&mut world, second, global(0.6));
    set_zone(&mut world, first, global(0.4));
    world.add_component(first, transform(Vec3::ZERO));

    assert_eq!(density_at(&mut world, Vec3::ZERO), 0.6);
}

#[test]
fn zones_on_other_layers_are_skipped() {
    let mut world = world();
    spawn(
        &mut world,
        Zone3D {
            layers: 0b10,
            ..global(1.0)
        },
        None,
    );
    prepare_zones(&mut world);
    let registry = world.resource::<ZoneOverrideRegistry>().clone();
    let fog_type = binding::<Fog>(&registry);

    let at = |layers| {
        evaluate_zones_3d(&world, Vec3::ZERO, ZoneLayerMask::new(layers), &fog_type, base())
            .unwrap()
            .density
            .value
    };
    assert_eq!(at(0b10), 1.0);
    assert_eq!(at(0b11), 1.0);
    assert_eq!(at(0b01), 0.0);
    assert_eq!(at(0), 0.0);
}

#[test]
fn weight_scales_the_zone_and_zero_weight_has_no_effect() {
    let mut world = world();
    let quarter = spawn(
        &mut world,
        Zone3D {
            weight: 0.25,
            ..global(1.0)
        },
        None,
    );
    assert_eq!(
        evaluate(&mut world, Vec3::ZERO),
        fog_result(0.25, Vec3::splat(0.25), false)
    );

    set_zone(
        &mut world,
        quarter,
        Zone3D {
            weight: 0.0,
            ..global(1.0)
        },
    );
    assert_eq!(evaluate(&mut world, Vec3::ZERO), base());

    set_zone(
        &mut world,
        quarter,
        Zone3D {
            weight: 4.0,
            ..global(1.0)
        },
    );
    assert_eq!(density_at(&mut world, Vec3::ZERO), 1.0, "weight clamps to 1");
}

#[test]
fn a_zone_weight_set_in_place_reaches_the_next_evaluation() {
    let mut world = world();
    let zone = spawn(&mut world, global(1.0), None);
    assert_eq!(density_at(&mut world, Vec3::ZERO), 1.0);

    world.get_component_mut::<Zone3D>(zone).unwrap().weight = 0.25;
    assert_eq!(density_at(&mut world, Vec3::ZERO), 0.25);
}

#[test]
fn lerp_parameters_interpolate_and_step_parameters_switch_at_half() {
    let mut world = world();
    let entity = spawn(
        &mut world,
        Zone3D {
            weight: 0.49,
            ..global(1.0)
        },
        None,
    );
    let below = evaluate(&mut world, Vec3::ZERO);
    assert_eq!(below.density.value, 0.49);
    assert_eq!(below.color.value, Vector3::splat(0.49));
    assert!(!below.enabled.value, "a step parameter waits for half strength");

    set_zone(
        &mut world,
        entity,
        Zone3D {
            weight: 0.5,
            ..global(1.0)
        },
    );
    let half = evaluate(&mut world, Vec3::ZERO);
    assert_eq!(half.density.value, 0.5);
    assert!(half.enabled.value);

    // A stepped bool also switches an effect off.
    let on = Fog {
        enabled: SettingOverride::inherit(true),
        ..base()
    };
    let off = Fog {
        enabled: SettingOverride::set(false),
        ..fog(1.0)
    };
    set_zone(&mut world, entity, zone(ZoneShape3D::Global, profile(off)));
    prepare_zones(&mut world);
    let registry = world.resource::<ZoneOverrideRegistry>().clone();
    let fog_type = binding::<Fog>(&registry);
    assert!(
        !evaluate_zones_3d(&world, Vec3::ZERO, ZoneLayerMask::ALL, &fog_type, on)
            .unwrap()
            .enabled
            .value
    );
}

#[test]
fn parameters_a_zone_does_not_override_keep_the_running_value() {
    let mut world = world();
    spawn(&mut world, global(0.7), None);
    let partial = Fog {
        density: SettingOverride::inherit(5.0),
        color: SettingOverride::set(Vector3::UNIT_X),
        enabled: SettingOverride::inherit(false),
    };
    spawn(
        &mut world,
        Zone3D {
            priority: 1,
            ..zone(ZoneShape3D::Global, profile(partial))
        },
        None,
    );

    let value = evaluate(&mut world, Vec3::ZERO);
    assert_eq!(value.density.value, 0.7);
    assert_eq!(value.color.value, Vector3::UNIT_X);
    assert!(value.enabled.value);
    assert!(!value.density.overrides, "the result keeps the base's flags");
}

#[test]
fn disabled_zones_and_inactive_nodes_do_not_take_part() {
    let mut world = world();
    spawn(&mut world, global(0.3), None);
    let disabled = spawn(
        &mut world,
        Zone3D {
            priority: 1,
            ..global(0.9)
        },
        None,
    );
    let inactive = spawn(
        &mut world,
        Zone3D {
            priority: 2,
            ..global(0.6)
        },
        None,
    );
    world.set_component_enabled::<Zone3D>(disabled, false);
    world.set_active(inactive, false);

    assert_eq!(density_at(&mut world, Vec3::ZERO), 0.3);

    world.set_component_enabled::<Zone3D>(disabled, true);
    assert_eq!(density_at(&mut world, Vec3::ZERO), 0.9);
}

#[test]
fn zones_without_the_override_a_loaded_profile_or_a_placement_are_skipped() {
    let mut world = world();
    spawn(&mut world, global(0.3), None);
    let wind_only = profile(Wind {
        speed: SettingOverride::set(2.0),
    });
    spawn(
        &mut world,
        Zone3D {
            priority: 1,
            ..zone(ZoneShape3D::Global, wind_only)
        },
        None,
    );
    spawn(
        &mut world,
        Zone3D {
            priority: 2,
            profile: Handle::new(AssetId::new()),
            ..global(0.9)
        },
        None,
    );
    spawn(
        &mut world,
        Zone3D {
            priority: 3,
            ..sphere(100.0, 0.0, 0.9)
        },
        None,
    );

    assert_eq!(density_at(&mut world, Vec3::ZERO), 0.3);
}

#[test]
fn an_unregistered_override_type_cannot_be_bound() {
    let mut world = World::new();
    install_zones(&mut world);
    let entity = world.spawn();
    world.add_component(entity, global(1.0));
    prepare_zones(&mut world);

    let err = world
        .resource::<ZoneOverrideRegistry>()
        .bind(&Fog::schema().type_name)
        .err()
        .expect("unregistered type fails loudly");
    assert_eq!(err.code, crate::ZoneErrorCode::UnknownType);
}

fn fog_result(density: f32, color: Vec3, enabled: bool) -> Fog {
    Fog {
        density: SettingOverride::inherit(density),
        color: SettingOverride::inherit(color.to_script()),
        enabled: SettingOverride::inherit(enabled),
    }
}

#[derive(Debug, Clone, PartialEq, Default, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.zone.tests.ColorTint", resolve_mode = Ordered)]
struct ColorTint {
    #[zone_field(blend = Lerp)]
    tint: SettingOverride<acacia_core::Color>,
}

#[test]
fn color_fields_blend_in_linear_light() {
    let mut world = world();
    let binding = {
        let registry = world.resource::<ZoneOverrideRegistry>();
        let batch = registry.begin_registration("color-tests").unwrap();
        let binding = batch.register::<ColorTint>().unwrap();
        batch.commit().unwrap();
        binding
    };
    let mut profile = ZoneProfile::default();
    insert_zone_override(
        &mut profile,
        &binding,
        ColorTint {
            tint: SettingOverride::set(acacia_core::Color::WHITE),
        },
    )
    .unwrap();
    let entity = world.spawn();
    world.add_component(
        entity,
        Zone3D {
            shape: ZoneShape3D::Global,
            weight: 0.5,
            profile: loaded(profile),
            ..Zone3D::default()
        },
    );
    let base = ColorTint {
        tint: SettingOverride::inherit(acacia_core::Color::BLACK),
    };
    prepare_zones(&mut world);
    let result = evaluate_zones_3d(&world, Vec3::ZERO, ZoneLayerMask::ALL, &binding, base).unwrap();
    let expected = acacia_core::Color::from_linear(Vector4::new(0.5, 0.5, 0.5, 1.0));
    assert!((result.tint.value.r() - expected.r()).abs() < 1e-6);
    assert!((result.tint.value.g() - expected.g()).abs() < 1e-6);
    assert!((result.tint.value.b() - expected.b()).abs() < 1e-6);
    assert_eq!(result.tint.value.a(), 1.0);
    assert!(
        result.tint.value.r() > 0.7,
        "linear midpoint encodes brighter than 0.5 in sRGB"
    );
}

#[test]
fn capsule_cylinder_and_hull_evaluate_and_invalid_transforms_are_omitted() {
    let mut world = world();
    spawn(
        &mut world,
        zone(
            ZoneShape3D::Cylinder {
                radius: 1.0,
                half_height: 2.0,
            },
            profile(fog(0.6)),
        ),
        Some(transform(Vec3::ZERO)),
    );
    assert_eq!(density_at(&mut world, Vec3::new(0.5, 1.5, 0.0)), 0.6);
    assert_eq!(density_at(&mut world, Vec3::new(1.5, 0.0, 0.0)), 0.0);

    spawn(
        &mut world,
        zone(
            ZoneShape3D::Capsule {
                radius: 1.0,
                half_height: 1.0,
            },
            profile(fog(0.8)),
        ),
        Some(transform(Vec3::new(10.0, 0.0, 0.0))),
    );
    assert_eq!(density_at(&mut world, Vec3::new(10.0, 1.5, 0.0)), 0.8);

    // Invalid zero-scale transform is cleanly omitted without producing NaNs.
    spawn(
        &mut world,
        zone(
            ZoneShape3D::ConvexHull {
                points: vec![Vector3::ZERO, Vector3::UNIT_X, Vector3::UNIT_Y, Vector3::UNIT_Z],
            },
            profile(fog(0.9)),
        ),
        Some(acacia_ecs::engine::world_transform_3d(
            Vec3::ZERO,
            Quat::IDENTITY,
            Vec3::ZERO,
        )),
    );
    assert_eq!(density_at(&mut world, Vec3::new(0.1, 0.1, 0.1)), 0.6);
}

#[test]
fn the_zones_resource_queries_and_evaluates_the_committed_3d_snapshot() {
    let mut world = world();
    spawn(
        &mut world,
        sphere(1.0, 0.0, 0.5),
        Some(transform(Vec3::new(5.0, 0.0, 0.0))),
    );
    prepare_zones(&mut world);
    let fog_type = binding::<Fog>(&world.resource::<ZoneOverrideRegistry>());
    let zones = world.resource::<Zones>();
    let inside = Vec3::new(5.0, 0.0, 0.0);

    let query = zones.query_3d(inside.to_script(), ZoneLayerMask::DEFAULT).unwrap();
    assert_eq!(query.point(), inside.to_script());
    assert_eq!(query.layers(), ZoneLayerMask::DEFAULT);
    assert_eq!(query.contributions(&fog_type, None).unwrap().len(), 1);
    assert_eq!(query, query_zones_3d(&world, inside, ZoneLayerMask::DEFAULT).unwrap());

    assert_eq!(
        zones
            .evaluate_3d(inside.to_script(), ZoneLayerMask::DEFAULT, &fog_type, base())
            .unwrap(),
        fog_result(0.5, Vec3::splat(0.5), true)
    );
    assert_eq!(
        zones
            .evaluate_3d(inside.to_script(), ZoneLayerMask::NONE, &fog_type, base())
            .unwrap(),
        base()
    );
    assert_eq!(
        zones
            .evaluate_3d(Vector3::ZERO, ZoneLayerMask::ALL, &fog_type, base())
            .unwrap(),
        base()
    );
}

#[test]
fn a_query_lists_the_zones_it_hits_in_resolution_order() {
    let mut world = world();
    let near_zone = Zone3D {
        priority: 2,
        ..sphere(1.0, 2.0, 0.5)
    };
    let near_profile = AssetRef::new(near_zone.profile.id());
    let near = spawn(&mut world, near_zone, Some(transform(Vec3::ZERO)));
    let everywhere = spawn(
        &mut world,
        Zone3D {
            priority: 2,
            ..global(1.0)
        },
        None,
    );
    let low = spawn(
        &mut world,
        Zone3D {
            priority: -1,
            weight: 0.5,
            ..global(0.25)
        },
        None,
    );
    spawn(
        &mut world,
        sphere(1.0, 0.0, 1.0),
        Some(transform(Vec3::new(50.0, 0.0, 0.0))),
    );
    prepare_zones(&mut world);

    let query = query_zones_3d(&world, Vec3::new(2.0, 0.0, 0.0), ZoneLayerMask::ALL).unwrap();
    let hits: Vec<ZoneHit> = query.hits().collect();
    assert_eq!(query.hits().len(), 3);
    assert_eq!(
        hits.iter()
            .map(|hit| (hit.entity, hit.priority, hit.is_global, hit.factor))
            .collect::<Vec<_>>(),
        [(low, -1, true, 0.5), (everywhere, 2, true, 1.0), (near, 2, false, 0.5)]
    );
    assert_eq!(hits[2].profile, near_profile);
    assert_ne!(hits[0].profile, hits[1].profile);

    let mut out = vec![hits[1]];
    assert_eq!(query.hits_into(&mut out), 3);
    assert_eq!(out, hits);

    let shared = crate::ZoneQuery::Query3D(query.clone());
    assert_eq!(shared.hits().len(), 3);
    assert_eq!(shared.hits().collect::<Vec<_>>(), hits);
    let mut shared_out = Vec::new();
    assert_eq!(shared.hits_into(&mut shared_out), 3);
    assert_eq!(shared_out, hits);

    let outside = query_zones_3d(&world, Vec3::new(20.0, 0.0, 0.0), ZoneLayerMask::NONE).unwrap();
    assert_eq!(outside.hits().len(), 0);
    assert_eq!(outside.hits_into(&mut out), 0);
    assert!(out.is_empty());
}
