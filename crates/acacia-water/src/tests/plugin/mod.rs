use acacia_core::ComponentTypeId;
use acacia_ecs::{FixedTimestep, GlobalTransform3D};
use glam::{Vec2, Vec3};

use super::*;
use crate::SurfaceWaves;

const STEP: f32 = 1.0 / 50.0;

fn ticking_app() -> App {
    let mut app = App::new();
    app.add_plugin(WaterPlugin);
    app.add_resource(FixedTimestep {
        fixed_delta_secs: STEP,
        delta_secs: STEP,
        ..FixedTimestep::new()
    });
    app
}

fn water_at(app: &mut App, surface: WaterSurface, origin: Vec3) -> acacia_core::Entity {
    let entity = app.world.spawn();
    app.world.insert(entity, surface);
    app.world.insert(
        entity,
        GlobalTransform3D {
            position: origin,
            ..GlobalTransform3D::identity()
        },
    );
    entity
}

#[test]
fn the_plugin_registers_the_water_components() {
    let mut app = App::new();
    app.add_plugin(WaterPlugin);

    for type_id in [
        ComponentTypeId::of::<WaterSurface>(),
        ComponentTypeId::of::<Buoyancy>(),
    ] {
        assert!(app.world.component_registry().get(type_id).is_some());
    }
    assert!(app.world.resource::<WaterSurfaces>().is_empty());
}

#[test]
fn the_plugin_registers_the_water_descriptors_when_nodes_load() {
    let mut app = App::new();
    app.add_resource(NodeComponentRegistry::new());
    app.add_plugin(WaterPlugin);

    let registry = app.world.resource::<NodeComponentRegistry>();
    assert!(registry.get_by_name("WaterSurface").is_some());
    assert!(registry.get_by_name("Buoyancy").is_some());
}

/// The waves stand where the fixed clock says at the start of each step,
/// the same on every run.
#[test]
fn the_water_moves_with_each_fixed_step() {
    let mut app = ticking_app();
    let origin = Vec3::new(5.0, 2.0, -5.0);
    water_at(&mut app, WaterSurface::default(), origin);
    let position = Vec3::new(12.0, 0.0, 3.0);
    let mut waves = SurfaceWaves::new(&WaterSurface::default().spectrum(), 1.0, 0);

    for step in 0..3 {
        app.update();
        let time = f64::from(step) * f64::from(STEP);
        waves.advance_to(time);
        let surfaces = app.world.resource::<WaterSurfaces>();
        assert_eq!(surfaces.time(), time);
        assert_eq!(
            surfaces.sample(position),
            Some(waves.sample(2.0, Vec2::new(7.0, 8.0)))
        );
    }
}

#[test]
fn a_disabled_surface_holds_no_water() {
    let mut app = ticking_app();
    let entity = water_at(&mut app, WaterSurface::default(), Vec3::ZERO);
    app.update();
    assert_eq!(app.world.resource::<WaterSurfaces>().len(), 1);

    app.world
        .set_component_enabled::<WaterSurface>(entity, false);
    app.update();
    let surfaces = app.world.resource::<WaterSurfaces>();
    assert!(surfaces.is_empty());
    assert_eq!(surfaces.sample(Vec3::ZERO), None);
}
