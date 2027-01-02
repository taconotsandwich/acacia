use super::*;
use crate::ContactShadowOverride;
use acacia_app::App;
use acacia_core::{AssetId, SettingOverride, Vector3};
use acacia_ecs::WorldTransform3D;
use acacia_loader::AssetServer;
use acacia_render::CurrentRenderZones;
use acacia_zone::engine::ZoneProfileHandle;
use acacia_zone::engine::{encode_zone_profile, insert_zone_override, prepare_zones, query_zones_3d};
use acacia_zone::{Zone3D, ZoneLayerMask, ZoneOverrideRegistry, ZoneProfile, ZoneQuery, ZoneShape3D};
use glam::Vec3;

#[test]
fn each_view_blends_contact_lengths_without_changing_renderer_sampling() {
    let mut app = App::new();
    app.add_plugin(crate::UnlitPlugin);
    acacia_zone::engine::install_zones(&mut app.world);
    assert!(
        app.world
            .resource::<ZoneOverrideRegistry>()
            .register::<ContactShadowOverride>()
            .is_ok()
    );
    let values = ContactShadowOverride {
        length: SettingOverride::set(2.5),
        max_distance: SettingOverride::set(10.0),
        thickness: SettingOverride::set(0.3),
    };
    let mut document = ZoneProfile::default();
    insert_zone_override(
        &mut document,
        &app.world
            .resource::<acacia_zone::ZoneOverrideRegistry>()
            .register()
            .unwrap(),
        values,
    )
    .unwrap();
    let bytes = encode_zone_profile(&document).unwrap();
    let profile = app
        .world
        .resource::<AssetServer>()
        .load_from_bytes::<ZoneProfile>(AssetId::new(), &bytes);
    assert_eq!(
        profile
            .get()
            .unwrap()
            .get(
                &app.world
                    .resource::<ZoneOverrideRegistry>()
                    .register::<ContactShadowOverride>()
                    .unwrap()
            )
            .unwrap()
            .unwrap(),
        values
    );
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        Zone3D::default()
            .with_shape(ZoneShape3D::cuboid(Vector3::splat(2.0)))
            .unwrap()
            .with_layers(acacia_zone::ZoneLayerMask::new(1))
            .with_weight(0.5)
            .unwrap()
            .with_profile_handle(profile),
    );
    app.world.add_component(entity, WorldTransform3D::identity());
    let base = ContactShadowConfig {
        steps: 33,
        half_resolution: false,
        ..Default::default()
    };
    let feature = AcaciaContactShadowFeature::with_config(base);
    prepare_zones(&mut app.world);
    for (point, layers, expected) in [
        (Vec3::ZERO, 1, [1.5, 30.0, 0.2]),
        (Vec3::splat(10.0), 1, [0.5, 50.0, 0.1]),
        (Vec3::ZERO, 2, [0.5, 50.0, 0.1]),
        (Vec3::ZERO, 1, [1.5, 30.0, 0.2]),
    ] {
        let query = ZoneQuery::Query3D(query_zones_3d(&app.world, point, ZoneLayerMask::new(layers)).unwrap());
        app.world.insert_resource(CurrentRenderZones { query, anchor: None });
        let actual = feature.config_for_view(&app.world);
        for (value, expected) in [actual.length, actual.max_distance, actual.thickness]
            .into_iter()
            .zip(expected)
        {
            assert!((value - expected).abs() < 1e-6);
        }
        assert_eq!(actual.steps, 33);
        assert!(!actual.half_resolution);
        assert_eq!(*feature.config(), base);
    }
    app.world.remove_resource::<CurrentRenderZones>();
    assert_eq!(feature.config_for_view(&app.world), base);
}

#[test]
fn inherited_contact_parameters_keep_the_renderer_value() {
    let mut app = App::new();
    app.add_plugin(crate::UnlitPlugin);
    acacia_zone::engine::install_zones(&mut app.world);
    let mut profile = ZoneProfile::default();
    insert_zone_override(
        &mut profile,
        &app.world
            .resource::<acacia_zone::ZoneOverrideRegistry>()
            .register()
            .unwrap(),
        ContactShadowOverride {
            length: SettingOverride::set(0.0),
            ..Default::default()
        },
    )
    .unwrap();
    let bytes = encode_zone_profile(&profile).unwrap();
    let profile = app
        .world
        .resource::<AssetServer>()
        .load_from_bytes::<ZoneProfile>(AssetId::new(), &bytes);
    let entity = app.world.spawn();
    app.world
        .add_component(entity, Zone3D::default().with_profile_handle(profile));
    prepare_zones(&mut app.world);
    let query = ZoneQuery::Query3D(query_zones_3d(&app.world, Vec3::ZERO, ZoneLayerMask::new(1)).unwrap());
    app.world.insert_resource(CurrentRenderZones { query, anchor: None });
    let feature = AcaciaContactShadowFeature::with_config(ContactShadowConfig {
        max_distance: 17.0,
        thickness: 0.7,
        ..Default::default()
    });
    let actual = feature.config_for_view(&app.world);
    assert_eq!(actual.length, 0.0);
    assert_eq!(actual.max_distance, 17.0);
    assert_eq!(actual.thickness, 0.7);
}

#[test]
fn contact_backside_flag_reuses_the_existing_uniform_layout() {
    assert_eq!(std::mem::size_of::<super::ContactParams>(), 160);
    assert_eq!(std::mem::offset_of!(super::ContactParams, padding), 20);
    assert_eq!(std::mem::offset_of!(super::ContactParams, light_indices), 32);
}
