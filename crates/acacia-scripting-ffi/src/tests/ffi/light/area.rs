use super::*;

#[test]
fn area_lights_round_trip_shape_and_compute_read_only_values() {
    let mut world = setup_world();
    world.register_component::<acacia_light3d::RectLight>("RectLight");
    world.register_component::<acacia_light3d::DiscLight>("DiscLight");
    enter_world(&mut world, |scope| {
        for (kind, id, power) in [
            (FfiLightType::RECT, 68, 600.0 * std::f32::consts::PI),
            (FfiLightType::DISC, 69, 400.0 * std::f32::consts::PI.powi(2)),
        ] {
            let entity = acacia_entity_create();
            let data = FfiLight {
                light_type: kind,
                color_r: 1.0,
                color_g: 0.8,
                color_b: 0.6,
                intensity: power,
                range: 999.0,
                inner_angle: 0.0,
                outer_angle: 0.0,
                casts_shadows: 0,
                contact_shadows: 1,
                angular_diameter: 0.0,
                source_radius: 0.0,
                shadow_resolution: 512,
                size_x: 2.0,
                size_y: 3.0,
                radius: 2.0,
                luminance: 999.0,
                atmosphere_light: acacia_scripting_core::FfiAtmosphereLight::NONE,
            };
            let expected_range = |data: &FfiLight| {
                if kind == FfiLightType::RECT {
                    acacia_light3d::RectLight {
                        intensity: data.intensity,
                        size: glam::Vec2::new(data.size_x, data.size_y),
                        ..Default::default()
                    }
                    .range()
                } else {
                    acacia_light3d::DiscLight {
                        intensity: data.intensity,
                        radius: data.radius,
                        ..Default::default()
                    }
                    .range()
                }
            };
            assert_eq!(unsafe { acacia_light_set(entity, &data) }, StatusCode::Ok);
            let mut read = data;
            assert_eq!(
                unsafe { acacia_light_get(entity, &mut read) },
                StatusCode::Ok
            );
            assert_eq!(read.light_type, kind);
            assert_eq!(read.intensity, power);
            assert!((read.luminance - 100.0).abs() < 1e-4);
            assert!(expected_range(&data) > 0.0);
            assert_eq!(read.range, expected_range(&data));
            assert_eq!(read.casts_shadows, 0);
            assert_eq!(read.contact_shadows, 1);
            assert_eq!(read.shadow_resolution, 512);
            let rust_entity = acacia_core::Entity::from(entity);
            scope.with_mut(|world| {
                assert_eq!(
                    crate::ffi::component_probe::managed_component_exists(world, rust_entity, id),
                    Some(true)
                );
                let count =
                    crate::ffi::component_probe::managed_component_count(world, rust_entity, 0)
                        .unwrap();
                assert!(
                    (0..count).any(|index| crate::ffi::component_probe::managed_component_at(
                        world,
                        rust_entity,
                        0,
                        index
                    ) == Some(id))
                );
            });
            let invalid = if kind == FfiLightType::RECT {
                FfiLight {
                    size_x: 0.0,
                    ..data
                }
            } else {
                FfiLight {
                    radius: f32::NAN,
                    ..data
                }
            };
            assert_eq!(
                unsafe { acacia_light_set(entity, &invalid) },
                StatusCode::InvalidArgument
            );
            enter_deferred();
            begin_script_overlay();
            let changed = FfiLight {
                intensity: power * 2.0,
                ..data
            };
            assert_eq!(
                unsafe { acacia_light_set(entity, &changed) },
                StatusCode::Ok
            );
            assert_eq!(
                unsafe { acacia_light_get(entity, &mut read) },
                StatusCode::Ok
            );
            assert!(
                (read.luminance - 200.0).abs() < 1e-4,
                "deferred setters expose the new luminance: {}",
                read.luminance
            );
            assert_eq!(read.range, expected_range(&changed));
            let resized = FfiLight {
                size_x: 4.0,
                size_y: 6.0,
                radius: 3.0,
                ..changed
            };
            assert_eq!(
                unsafe { acacia_light_set(entity, &resized) },
                StatusCode::Ok
            );
            assert_eq!(
                unsafe { acacia_light_get(entity, &mut read) },
                StatusCode::Ok
            );
            assert_eq!(read.range, expected_range(&resized));
            let dark = FfiLight {
                intensity: 0.0,
                ..resized
            };
            assert_eq!(unsafe { acacia_light_set(entity, &dark) }, StatusCode::Ok);
            assert_eq!(
                unsafe { acacia_light_get(entity, &mut read) },
                StatusCode::Ok
            );
            assert_eq!(read.range, 0.0);
            end_script_overlay();
            exit_deferred();
            let _ = crate::domain_commands::take_domain_commands();
        }
    })
    .expect("no world is bound");
}
