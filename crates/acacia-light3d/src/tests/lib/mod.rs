use super::*;
use acacia_app::App;
use acacia_core::{Vector2, Vector3};
use acacia_node::{NodeComponentRegistry, NodePlugin};

#[test]
fn atmosphere_roles_round_trip_through_scene_serialization() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(LightPlugin3D);
    let source = app.world.spawn();
    let target = app.world.spawn();
    let registry = app.world.remove_resource::<NodeComponentRegistry>().unwrap();
    let descriptor = registry.get_by_name("DirectionalLight3D").unwrap();
    for role in [
        AtmosphereLight::None,
        AtmosphereLight::Primary,
        AtmosphereLight::Secondary,
    ] {
        app.world.add_component(
            source,
            DirectionalLight3D {
                atmosphere_light: role,
                ..Default::default()
            },
        );
        let data = descriptor.serialize_fn.as_ref().unwrap()(&app.world, source)
            .unwrap()
            .unwrap();
        (descriptor.deserialize_fn)(&mut app.world, target, &data).unwrap();
        let light = app.world.get_component::<DirectionalLight3D>(target).unwrap();
        assert_eq!(light.atmosphere_light, role);
        assert_eq!(light.angular_diameter, 0.00925);
    }
}

#[test]
fn area_light_luminance_follows_flux_and_emitting_area() {
    let rect = RectLight {
        intensity: 600.0 * std::f32::consts::PI,
        size: Vector2::new(2.0, 3.0),
        ..Default::default()
    };
    assert!((rect.luminance() - 100.0).abs() < 1e-4);
    let disc = DiscLight {
        intensity: 400.0 * std::f32::consts::PI.powi(2),
        radius: 2.0,
        ..Default::default()
    };
    assert!((disc.luminance() - 100.0).abs() < 1e-4);
}

#[test]
fn area_light_luminance_is_zero_for_negative_or_non_finite_flux() {
    for intensity in [-1.0, -600.0, f32::NEG_INFINITY, f32::INFINITY, f32::NAN] {
        let rect = RectLight {
            intensity,
            ..Default::default()
        };
        assert_eq!(rect.luminance(), 0.0, "{intensity}");
        let disc = DiscLight {
            intensity,
            ..Default::default()
        };
        assert_eq!(disc.luminance(), 0.0, "{intensity}");
    }
}

#[test]
fn area_light_range_ends_where_the_light_falls_under_the_cutoff() {
    use std::f32::consts::PI;
    let reach = (300.0 / (PI * AREA_LIGHT_CUTOFF_LUX)).sqrt();
    let rect = RectLight {
        intensity: 300.0,
        size: Vector2::new(1.0, 0.5),
        ..Default::default()
    };
    assert!((rect.range() - (reach + 0.5 * 1.25f32.sqrt())).abs() < 1e-4);
    let disc = DiscLight {
        intensity: 300.0,
        radius: 0.4,
        ..Default::default()
    };
    assert!((disc.range() - (reach + 0.4)).abs() < 1e-4);
    // A disc lights the point on its axis at distance d with
    // P / (pi (r^2 + d^2)): just under the cutoff at its range.
    let on_axis = 300.0 / (PI * (0.4f32.powi(2) + disc.range().powi(2)));
    assert!(
        on_axis <= AREA_LIGHT_CUTOFF_LUX && on_axis > 0.9 * AREA_LIGHT_CUTOFF_LUX,
        "{on_axis} lux at the range"
    );
    // Four times the power reaches twice as far past the extent.
    let brighter = DiscLight {
        intensity: 1200.0,
        ..disc.clone()
    };
    assert!((brighter.range() - (2.0 * reach + 0.4)).abs() < 1e-3);
    // A light that emits nothing reaches nothing.
    for dark in [
        RectLight {
            intensity: 0.0,
            ..rect.clone()
        },
        RectLight {
            intensity: f32::NAN,
            ..rect.clone()
        },
        RectLight {
            size: Vector2::new(0.0, 1.0),
            ..rect.clone()
        },
    ] {
        assert_eq!(dark.range(), 0.0, "{dark:?}");
    }
    for dark in [
        DiscLight {
            intensity: -1.0,
            ..disc.clone()
        },
        DiscLight {
            radius: 0.0,
            ..disc.clone()
        },
    ] {
        assert_eq!(dark.range(), 0.0, "{dark:?}");
    }
}

#[test]
fn area_light_shapes_and_settings_round_trip_through_node_descriptors() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(LightPlugin3D);
    let source = app.world.spawn();
    let target = app.world.spawn();
    let rect = RectLight {
        size: Vector2::new(2.0, 3.0),
        intensity: 1200.0,
        contact_shadows: true,
        ..Default::default()
    };
    let disc = DiscLight {
        radius: 2.0,
        intensity: 1600.0,
        casts_shadows: false,
        ..Default::default()
    };
    app.world.add_component(source, rect.clone());
    app.world.add_component(source, disc.clone());
    let registry = app.world.remove_resource::<NodeComponentRegistry>().unwrap();
    for name in ["RectLight", "DiscLight"] {
        let descriptor = registry.get_by_name(name).unwrap();
        let data = descriptor.serialize_fn.as_ref().unwrap()(&app.world, source)
            .unwrap()
            .unwrap();
        (descriptor.deserialize_fn)(&mut app.world, target, &data).unwrap();
    }
    assert_eq!(app.world.get_component::<RectLight>(target).as_deref(), Some(&rect));
    assert_eq!(app.world.get_component::<DiscLight>(target).as_deref(), Some(&disc));
}

#[test]
fn light3d_plugin_registers_components_and_node_descriptors() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(LightPlugin3D);

    assert!(
        app.world
            .component_registry()
            .iter()
            .any(|info| info.name == "DirectionalLight3D")
    );
    let registry = app.world.resource::<NodeComponentRegistry>();
    assert!(registry.get_by_name("DirectionalLight3D").is_some());
    assert!(registry.get_by_name("PointLight3D").is_some());
    assert!(registry.get_by_name("SpotLight3D").is_some());
    assert!(registry.get_by_name("RectLight").is_some());
    assert!(registry.get_by_name("DiscLight").is_some());
    assert!(registry.get_by_name("ReflectionProbe").is_some());
    assert!(registry.get_by_name("ProbeVolume").is_some());
    assert!(
        app.world
            .component_registry()
            .iter()
            .any(|info| info.name == "ProbeVolume")
    );
}
#[test]
fn reflection_probe_data_round_trips_and_is_keyed_by_scene_and_node() {
    use crate::ReflectionProbeData;
    let node = "d30d537a-dc23-42ba-a417-063c6158d05a".parse().unwrap();
    let path = ReflectionProbeData::baked_path(std::path::Path::new("scenes/room.acacia"), node);
    assert_eq!(
        path,
        std::path::Path::new("scenes/room.lighting-reflection-d30d537a-dc23-42ba-a417-063c6158d05a.acaciadata")
    );
    let pixels = vec![0x3c00; (4 + 1) * 6 * 4];
    let data = ReflectionProbeData::new(2, 2, pixels).unwrap();
    assert_eq!((data.face_size(), data.mip_count()), (2, 2));
    assert_eq!(
        acacia_binary::typed_payload::decode::<ReflectionProbeData>(
            <ReflectionProbeData as acacia_core::Asset>::TYPE_NAME,
            &data.encode().unwrap()
        )
        .unwrap(),
        data
    );
    assert_eq!(ReflectionProbeData::decode(&data.encode().unwrap()).unwrap(), data);
    assert!(ReflectionProbeData::new(2, 2, vec![0; 24]).is_err());
    let mut trailing = data.encode().unwrap();
    trailing.push(0);
    assert!(ReflectionProbeData::decode(&trailing).is_err());
    for (face, mips) in [(0, 1), (3, 1), (2, 0), (2, 3), (1 << 31, 1)] {
        assert!(ReflectionProbeData::new(face, mips, Vec::new()).is_err());
    }
    use acacia_loader::AssetLoader;
    let mut context = acacia_loader::LoadContext::new(acacia_core::AssetId::new());
    assert_eq!(
        crate::reflection_data::ReflectionProbeDataLoader
            .load(&data.encode().unwrap(), &mut context)
            .unwrap(),
        data
    );
    assert!(
        crate::reflection_data::ReflectionProbeDataLoader
            .load(&trailing, &mut context)
            .is_err()
    );
}

#[test]
fn reflection_probe_settings_round_trip_through_the_scene_descriptor() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(LightPlugin3D);
    let source = app.world.spawn();
    let target = app.world.spawn();
    let probe = ReflectionProbe {
        mode: ReflectionProbeMode::Realtime,
        update: ReflectionProbeUpdate::OnDemand,
        time_sliced: false,
        influence: ReflectionProbeInfluence::Sphere,
        center: Vector3::new(1.0, 2.0, 3.0),
        size: Vector3::new(8.0, 6.0, 4.0),
        radius: 4.0,
        blend_distance: 0.5,
        box_projection: false,
        importance: 5,
        culling_mask: 0x1234,
    };
    app.world.add_component(source, probe.clone());
    let registry = app.world.remove_resource::<NodeComponentRegistry>().unwrap();
    let descriptor = registry.get_by_name("ReflectionProbe").unwrap();
    let data = descriptor.serialize_fn.as_ref().unwrap()(&app.world, source)
        .unwrap()
        .unwrap();
    (descriptor.deserialize_fn)(&mut app.world, target, &data).unwrap();
    assert_eq!(
        app.world.get_component::<ReflectionProbe>(target).as_deref(),
        Some(&probe)
    );
}

#[test]
fn missing_atmosphere_role_defaults_through_scene_deserialization() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(LightPlugin3D);
    let source = app.world.spawn();
    let target = app.world.spawn();
    let expected = DirectionalLight3D {
        intensity: 42_000.0,
        angular_diameter: 0.7,
        ..Default::default()
    };
    app.world.add_component(source, expected.clone());
    let registry = app.world.remove_resource::<NodeComponentRegistry>().unwrap();
    let descriptor = registry.get_by_name("DirectionalLight3D").unwrap();
    let mut data = descriptor.serialize_fn.as_ref().unwrap()(&app.world, source)
        .unwrap()
        .unwrap();
    assert!(data.as_table_mut().unwrap().remove("atmosphere_light").is_some());

    (descriptor.deserialize_fn)(&mut app.world, target, &data).expect("a scene without an atmosphere role loads");
    assert_eq!(
        app.world.get_component::<DirectionalLight3D>(target).as_deref(),
        Some(&expected)
    );
}
