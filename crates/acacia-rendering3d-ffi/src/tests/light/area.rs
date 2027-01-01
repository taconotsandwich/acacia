use super::*;
use crate::ffi_types::{FfiDiscLight, FfiLightBakeMode, FfiRectLight};
use acacia_core::Vector2;

/// The getter of a value an area light derives.
type Derived = for<'a> extern "C" fn(FfiEntity, Out<'a, f32>) -> StatusCode;

fn derived(get: Derived, entity: acacia_core::Entity) -> f32 {
    read(get, entity.into(), f32::NAN)
}

fn assert_discoverable(world: &World, entity: acacia_core::Entity, id: u32) {
    use acacia_scripting_ffi::ffi::component_probe::{
        managed_component_at, managed_component_count, managed_component_exists,
    };
    assert_eq!(managed_component_exists(world, entity, id), Some(true));
    let count = managed_component_count(world, entity, 0).unwrap();
    assert!((0..count).any(|index| managed_component_at(world, entity, 0, index) == Some(id)));
}

#[test]
fn rect_light_round_trips_its_shape_and_derives_luminance_and_range() {
    let mut world = setup_world();
    let entity = world.spawn();
    world.add_component(entity, RectLight::default());
    enter_world(&mut world, |scope| {
        use acacia_core::engine::{TextureRefParts, asset_id_from_bytes, texture_ref_from_parts};
        let power = 600.0 * std::f32::consts::PI;
        let cookie_asset = texture_ref_from_parts(TextureRefParts::Texture(asset_id_from_bytes([11; 16])));
        let data = FfiRectLight {
            cookie: FfiTextureRef::from(cookie_asset),
            color_r: 1.0,
            color_g: 0.8,
            color_b: 0.6,
            intensity: power,
            size_x: 2.0,
            size_y: 3.0,
            color_temperature: 3000.0,
            shadow_bias_depth: 0.01,
            shadow_bias_slope: 2.0,
            shadow_bias_normal: 0.03,
            shadow_resolution: 512,
            layer_mask: 0b0011,
            casts_shadows: 0,
            contact_shadows: 1,
            use_color_temperature: 1,
            has_shadow_bias: 1,
            bake_mode: FfiLightBakeMode::MIXED,
        };
        let expected_range = |data: &FfiRectLight| {
            RectLight::default()
                .with_intensity(data.intensity)
                .unwrap()
                .with_size(Vector2::new(data.size_x, data.size_y))
                .unwrap()
                .range()
        };
        assert_eq!(acacia_rect_light_set(entity.into(), Some(&data)), StatusCode::Ok);
        assert_eq!(
            read(acacia_rect_light_get, entity.into(), encode_rect(&RectLight::default())),
            data
        );
        assert!((derived(acacia_rect_light_get_luminance, entity) - 100.0).abs() < 1e-4);
        assert!(expected_range(&data) > 0.0);
        assert_eq!(derived(acacia_rect_light_get_range, entity), expected_range(&data));
        scope.with_mut(|world| assert_discoverable(world, entity, 68));
        for (invalid, message) in [
            (
                FfiRectLight { size_x: 0.0, ..data },
                "every side of a light's or probe's size must be finite and positive",
            ),
            (
                FfiRectLight {
                    size_y: f32::NAN,
                    ..data
                },
                "every side of a light's or probe's size must be finite and positive",
            ),
            (
                FfiRectLight {
                    casts_shadows: 2,
                    ..data
                },
                "light shadow flags must be 0 or 1",
            ),
        ] {
            assert_eq!(
                acacia_rect_light_set(entity.into(), Some(&invalid)),
                StatusCode::InvalidArgument
            );
            assert_eq!(peek_last_error(), message);
        }
        enter_deferred();
        begin_script_overlay();
        let changed = FfiRectLight {
            intensity: power * 2.0,
            ..data
        };
        assert_eq!(acacia_rect_light_set(entity.into(), Some(&changed)), StatusCode::Ok);
        let luminance = derived(acacia_rect_light_get_luminance, entity);
        assert!(
            (luminance - 200.0).abs() < 1e-4,
            "deferred sets expose the new luminance: {luminance}"
        );
        assert_eq!(derived(acacia_rect_light_get_range, entity), expected_range(&changed));
        let resized = FfiRectLight {
            size_x: 4.0,
            size_y: 6.0,
            ..changed
        };
        assert_eq!(acacia_rect_light_set(entity.into(), Some(&resized)), StatusCode::Ok);
        assert_eq!(derived(acacia_rect_light_get_range, entity), expected_range(&resized));
        let dark = FfiRectLight {
            intensity: 0.0,
            ..resized
        };
        assert_eq!(acacia_rect_light_set(entity.into(), Some(&dark)), StatusCode::Ok);
        assert_eq!(derived(acacia_rect_light_get_range, entity), 0.0);
        end_script_overlay();
        exit_deferred();
        scope.with_mut(|world| {
            assert_eq!(flush_core_commands(world), StatusCode::Ok);
            let live = world.get_component::<RectLight>(entity).unwrap();
            assert_eq!(live.intensity(), 0.0);
            assert_eq!(live.cookie(), cookie_asset);
            assert_eq!(live.layer_mask(), acacia_app::RenderLayerMask::new(0b0011));
        });
    })
    .expect("no world is bound");
}

#[test]
fn disc_light_round_trips_its_shape_and_derives_luminance_and_range() {
    let mut world = setup_world();
    let entity = world.spawn();
    world.add_component(entity, DiscLight::default());
    enter_world(&mut world, |scope| {
        let power = 400.0 * std::f32::consts::PI.powi(2);
        let data = FfiDiscLight {
            color_r: 1.0,
            color_g: 0.8,
            color_b: 0.6,
            intensity: power,
            radius: 2.0,
            color_temperature: 7500.0,
            shadow_bias_depth: 0.0,
            shadow_bias_slope: 0.0,
            shadow_bias_normal: 0.0,
            shadow_resolution: 512,
            layer_mask: 0b1110,
            casts_shadows: 1,
            contact_shadows: 0,
            use_color_temperature: 0,
            has_shadow_bias: 0,
            bake_mode: FfiLightBakeMode::MIXED,
        };
        let expected_range = |data: &FfiDiscLight| {
            DiscLight::default()
                .with_intensity(data.intensity)
                .unwrap()
                .with_radius(data.radius)
                .unwrap()
                .range()
        };
        assert_eq!(acacia_disc_light_set(entity.into(), Some(&data)), StatusCode::Ok);
        assert_eq!(
            read(acacia_disc_light_get, entity.into(), encode_disc(&DiscLight::default())),
            data
        );
        assert!((derived(acacia_disc_light_get_luminance, entity) - 100.0).abs() < 1e-4);
        assert!(expected_range(&data) > 0.0);
        assert_eq!(derived(acacia_disc_light_get_range, entity), expected_range(&data));
        scope.with_mut(|world| assert_discoverable(world, entity, 69));
        assert_eq!(
            acacia_disc_light_set(
                entity.into(),
                Some(&FfiDiscLight {
                    radius: f32::NAN,
                    ..data
                })
            ),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "radius must be finite and positive");
        enter_deferred();
        begin_script_overlay();
        let changed = FfiDiscLight {
            intensity: power * 2.0,
            radius: 3.0,
            ..data
        };
        assert_eq!(acacia_disc_light_set(entity.into(), Some(&changed)), StatusCode::Ok);
        let luminance = derived(acacia_disc_light_get_luminance, entity);
        let expected = DiscLight::default()
            .with_intensity(changed.intensity)
            .unwrap()
            .with_radius(changed.radius)
            .unwrap()
            .luminance();
        assert!(
            (luminance - expected).abs() < 1e-4,
            "deferred sets expose the new luminance: {luminance}"
        );
        assert_eq!(derived(acacia_disc_light_get_range, entity), expected_range(&changed));
        end_script_overlay();
        exit_deferred();
        scope.with_mut(|world| {
            assert_eq!(flush_core_commands(world), StatusCode::Ok);
            let live = world.get_component::<DiscLight>(entity).unwrap();
            assert_eq!(live.radius(), 3.0);
            assert_eq!(live.layer_mask(), acacia_app::RenderLayerMask::new(0b1110));
        });
    })
    .expect("no world is bound");
}

#[test]
fn area_light_derived_getters_report_a_missing_light_and_a_null_out() {
    let mut world = setup_world();
    let entity = world.spawn();
    enter_world(&mut world, |_| {
        let mut value = 0.0;
        let getters: [(Derived, &str); 4] = [
            (acacia_rect_light_get_luminance, "entity has no RectLight component"),
            (acacia_rect_light_get_range, "entity has no RectLight component"),
            (acacia_disc_light_get_luminance, "entity has no DiscLight component"),
            (acacia_disc_light_get_range, "entity has no DiscLight component"),
        ];
        for (get, message) in getters {
            assert_eq!(get(entity.into(), Out::from(&mut value)), StatusCode::ComponentNotFound);
            assert_eq!(peek_last_error(), message);
            assert_eq!(get(entity.into(), Out::null()), StatusCode::InvalidArgument);
            assert_eq!(peek_last_error(), "out: null pointer");
        }
    })
    .expect("no world is bound");
}
