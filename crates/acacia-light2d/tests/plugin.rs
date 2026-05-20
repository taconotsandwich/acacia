//! Integration tests for `Light2DPlugin`.
//!
//! Mirrors the style of `crates/acacia/tests/plugins_2d.rs`.

use acacia_app::App;
use acacia_light2d::{
    AmbientLight2D, DirectionalLight2D, Light2DActive, Light2DPlugin, PointLight2D, ShadowCaster2D,
};
use acacia_node::{NodeComponentRegistry, NodePlugin};
use glam::{Vec2, Vec3};

#[test]
fn light2d_plugin_instantiates() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(Light2DPlugin);
}

#[test]
fn light2d_registers_all_components() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(Light2DPlugin);

    let reg = app.world.component_registry();
    assert!(
        reg.iter().any(|info| info.name == "PointLight2D"),
        "PointLight2D not in component registry"
    );
    assert!(
        reg.iter().any(|info| info.name == "DirectionalLight2D"),
        "DirectionalLight2D not in component registry"
    );
    assert!(
        reg.iter().any(|info| info.name == "AmbientLight2D"),
        "AmbientLight2D not in component registry"
    );
    assert!(
        reg.iter().any(|info| info.name == "ShadowCaster2D"),
        "ShadowCaster2D not in component registry"
    );
}

#[test]
fn light2d_registers_all_node_descriptors() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(Light2DPlugin);

    let registry = app.world.resource::<NodeComponentRegistry>();
    assert!(
        registry.get_by_name("PointLight2D").is_some(),
        "PointLight2D descriptor missing"
    );
    assert!(
        registry.get_by_name("DirectionalLight2D").is_some(),
        "DirectionalLight2D descriptor missing"
    );
    assert!(
        registry.get_by_name("AmbientLight2D").is_some(),
        "AmbientLight2D descriptor missing"
    );
    assert!(
        registry.get_by_name("ShadowCaster2D").is_some(),
        "ShadowCaster2D descriptor missing"
    );
}

#[test]
fn light2d_inserts_active_resource() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(Light2DPlugin);

    assert!(
        app.world.get_resource::<Light2DActive>().is_some(),
        "Light2DActive resource not inserted by Light2DPlugin"
    );
}

#[test]
fn light2d_round_trips_components_on_entity() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(Light2DPlugin);

    let entity = app.world.spawn();

    app.world.add_component(entity, PointLight2D::default());
    app.world
        .add_component(entity, DirectionalLight2D::default());
    app.world.add_component(entity, AmbientLight2D::default());
    app.world.add_component(entity, ShadowCaster2D::default());

    assert_eq!(
        app.world.get_component::<PointLight2D>(entity),
        Some(&PointLight2D::default())
    );
    assert_eq!(
        app.world.get_component::<DirectionalLight2D>(entity),
        Some(&DirectionalLight2D::default())
    );
    assert_eq!(
        app.world.get_component::<AmbientLight2D>(entity),
        Some(&AmbientLight2D::default())
    );
    assert_eq!(
        app.world.get_component::<ShadowCaster2D>(entity),
        Some(&ShadowCaster2D::default())
    );
}

#[test]
fn light2d_round_trips_non_default_values() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(Light2DPlugin);

    let entity = app.world.spawn();

    let point = PointLight2D {
        color: Vec3::new(1.0, 0.5, 0.0),
        intensity: 3.0,
        radius: 8.0,
        falloff: 2.0,
    };
    let directional = DirectionalLight2D {
        color: Vec3::new(0.8, 0.8, 1.0),
        intensity: 0.5,
        direction: Vec2::new(1.0, 0.0),
    };
    let ambient = AmbientLight2D {
        color: Vec3::new(0.2, 0.2, 0.2),
        intensity: 0.1,
    };
    let shadow = ShadowCaster2D {
        shape: vec![
            Vec2::new(-1.0, -1.0),
            Vec2::new(1.0, -1.0),
            Vec2::new(0.0, 1.0),
        ],
    };

    app.world.add_component(entity, point.clone());
    app.world.add_component(entity, directional.clone());
    app.world.add_component(entity, ambient.clone());
    app.world.add_component(entity, shadow.clone());

    assert_eq!(
        app.world.get_component::<PointLight2D>(entity),
        Some(&point)
    );
    assert_eq!(
        app.world.get_component::<DirectionalLight2D>(entity),
        Some(&directional)
    );
    assert_eq!(
        app.world.get_component::<AmbientLight2D>(entity),
        Some(&ambient)
    );
    assert_eq!(
        app.world.get_component::<ShadowCaster2D>(entity),
        Some(&shadow)
    );
}

#[test]
fn light2d_active_absent_without_plugin() {
    let app = App::new();
    assert!(
        app.world.get_resource::<Light2DActive>().is_none(),
        "Light2DActive must not be present in a bare App — Light2DPlugin is opt-in"
    );
}
