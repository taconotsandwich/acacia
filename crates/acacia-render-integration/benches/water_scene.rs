//! The sea the water benchmarks draw: a sloping floor with posts in it, which
//! stand in an ocean under the default wind, or dry.

use acacia_app::App;
use acacia_core::Vector4;
use acacia_ecs::{Entity, WorldTransform3D};
use acacia_gpu::GpuDevice;
use acacia_light3d::DirectionalLight3D;
use acacia_material::PbrMaterial;
use acacia_render::FrameTargetDescriptor;
use acacia_water::{WaterPlugin, WaterSurface};
use glam::{Quat, Vec3};

use crate::render_pass_scenes as scenes;

fn sand() -> PbrMaterial {
    PbrMaterial::default()
        .with_base_color(acacia_core::Color::from_linear(Vector4::new(0.8, 0.7, 0.5, 1.0)))
        .with_roughness(0.9)
}

/// The floor and its posts under a sun, seen from 4 m above the water's rest
/// height, with the horizon a quarter down the picture.
pub(crate) fn sea(gpu: &GpuDevice, water: bool) -> App {
    let target = FrameTargetDescriptor::game_view(scenes::WIDTH, scenes::HEIGHT).with_debug_readback();
    let (mut app, camera) = scenes::base_app(gpu, target);
    app.add_plugin(WaterPlugin);
    let mut view = app.world.get_component_mut::<WorldTransform3D>(camera);
    **view.as_mut().expect("the camera") =
        acacia_ecs::engine::world_transform_3d(Vec3::new(0.0, 4.0, 0.0), Quat::from_rotation_x(0.27), Vec3::ONE);
    let sun = app.world.spawn();
    app.world
        .add_component(sun, DirectionalLight3D::default().with_casts_shadows(false));
    app.world.add_component(
        sun,
        acacia_ecs::engine::world_transform_3d(
            Vec3::ZERO,
            Quat::from_rotation_arc(Vec3::Z, Vec3::new(0.0, -0.8, 0.6)),
            Vec3::ONE,
        ),
    );
    scenes::spawn_box(
        &mut app,
        sand(),
        acacia_ecs::engine::world_transform_3d(
            Vec3::new(0.0, -8.0, 100.0),
            Quat::from_rotation_x(0.05),
            Vec3::new(400.0, 1.0, 240.0),
        ),
    );
    for index in 0..24_u32 {
        let position = Vec3::new((index % 6) as f32 * 8.0 - 20.0, -1.0, 12.0 + (index / 6) as f32 * 10.0);
        scenes::spawn_box(
            &mut app,
            scenes::white(),
            acacia_ecs::engine::world_transform_3d(position, Quat::IDENTITY, Vec3::new(1.0, 6.0, 1.0)),
        );
    }
    if water {
        spawn_ocean(&mut app);
    }
    app
}

fn spawn_ocean(app: &mut App) -> Entity {
    let ocean = app.world.spawn();
    app.world.add_component(ocean, WaterSurface::default());
    app.world.add_component(ocean, WorldTransform3D::default());
    ocean
}
