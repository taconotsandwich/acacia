use super::*;
use acacia_app::App;
use acacia_node::{NodeComponentRegistry, NodePlugin};

#[test]
fn area_light_luminance_follows_flux_and_emitting_area() {
    let rect = RectLight {
        intensity: 600.0 * std::f32::consts::PI,
        size: glam::Vec2::new(2.0, 3.0),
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
fn area_light_shapes_and_settings_round_trip_through_node_descriptors() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(LightPlugin3D);
    let source = app.world.spawn();
    let target = app.world.spawn();
    let rect = RectLight {
        size: glam::Vec2::new(2.0, 3.0),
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
    let registry = app
        .world
        .remove_resource::<NodeComponentRegistry>()
        .unwrap();
    for name in ["RectLight", "DiscLight"] {
        let descriptor = registry.get_by_name(name).unwrap();
        let data = descriptor.serialize_fn.as_ref().unwrap()(&app.world, source)
            .unwrap()
            .unwrap();
        (descriptor.deserialize_fn)(&mut app.world, target, &data).unwrap();
    }
    assert_eq!(
        app.world.get_component::<RectLight>(target).as_deref(),
        Some(&rect)
    );
    assert_eq!(
        app.world.get_component::<DiscLight>(target).as_deref(),
        Some(&disc)
    );
}

#[test]
fn light3d_plugin_registers_components_and_node_descriptors() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(LightPlugin3D);

    assert!(app
        .world
        .component_registry()
        .iter()
        .any(|info| info.name == "DirectionalLight3D"));
    let registry = app.world.resource::<NodeComponentRegistry>();
    assert!(registry.get_by_name("DirectionalLight3D").is_some());
    assert!(registry.get_by_name("PointLight3D").is_some());
    assert!(registry.get_by_name("SpotLight3D").is_some());
    assert!(registry.get_by_name("RectLight").is_some());
    assert!(registry.get_by_name("DiscLight").is_some());
}
