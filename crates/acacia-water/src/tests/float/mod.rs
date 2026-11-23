use acacia_app::App;
use acacia_ecs::{FixedTimestep, GlobalTransform3D};

use super::*;
use crate::{WaterPlugin, WaterSurface};

const STEP: f32 = 1.0 / 60.0;

fn clock() -> FixedTimestep {
    FixedTimestep {
        fixed_delta_secs: STEP,
        delta_secs: STEP,
        max_iterations: 1,
        ..FixedTimestep::new()
    }
}

fn still_water(app: &mut App) {
    let water = app.world.spawn();
    app.world.insert(
        water,
        WaterSurface {
            wind_speed: 0.0,
            ..WaterSurface::default()
        },
    );
    app.world.insert(water, GlobalTransform3D::identity());
}

fn run(app: &mut App, steps: usize) {
    for _ in 0..steps {
        app.update();
    }
}

#[test]
fn a_world_without_physics_floats_nothing() {
    let mut app = App::new();
    app.add_plugin(WaterPlugin);
    app.add_resource(clock());
    still_water(&mut app);
    let body = app.world.spawn();
    app.world.insert(body, Buoyancy::default());
    app.world.insert(body, GlobalTransform3D::identity());

    run(&mut app, 2);

    assert_eq!(app.world.resource::<WaterSurfaces>().len(), 1);
}
