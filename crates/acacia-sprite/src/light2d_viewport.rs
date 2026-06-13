//! Per-frame system that computes the active `Camera2D`'s world-space viewport
//! and writes it to `Light2DViewport` so `prepare_lights_2d` can CPU-cull
//! point lights and the light2d render feature can reconstruct world-space
//! fragment positions.
//!
//! Only does work when `Light2DActive` is in the world. Without it the system
//! returns immediately, leaving the sprite render path byte-identical to its
//! pre-Phase-4 behaviour.
//!
//! Registered into `PreRender` under the label `"PrepareLight2DViewport"`,
//! ordered before `"PrepareLights2D"`, so the viewport data is visible when
//! the light prep step runs.
//!
//! The `Light2DViewport` resource is initialised to `Default` by
//! `SpritePlugin::build` so it always exists in the world once
//! `SpritePlugin` is loaded. The system can therefore use
//! `Option<ResMut<Light2DViewport>>` without any insert-if-absent logic.

use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::transform2d::GlobalTransform2D;
use acacia_ecs::Active;
use acacia_light2d::{Light2DActive, Light2DViewport};

use crate::camera2d::{viewport_rect_from_transform, Camera2D, PixelsPerUnit, ScreenSize};

/// `PreRender` system: find the active `Camera2D`, compute its world-space
/// viewport AABB and the `cam_uniform` used by the light2d shader to
/// reconstruct per-fragment world positions, then update `Light2DViewport`.
///
/// Active camera selection: highest `Camera2D.priority` wins; ties broken by
/// entity index order (whichever appears first when iterating the query).
/// This mirrors the selection done by `prepare_sprite_view_uniform_system`.
///
/// No-ops when:
/// - `Light2DActive` is absent (light2d plugin not installed).
/// - `Light2DViewport` is absent (should not happen after `SpritePlugin::build`
///   inserts the default, but guarded via `Option<ResMut>` for safety).
/// - No entity has both `Camera2D` and `GlobalTransform2D`.
///
/// When no camera is found the `Light2DViewport` is left unchanged from the
/// previous frame; `prepare_lights_2d` will still use whatever value is
/// present, which is correct (keeps the last valid frame's viewport).
pub fn prepare_light2d_viewport_system(
    cameras: Query<'_, (&'static Camera2D, &'static GlobalTransform2D), Active>,
    screen: Option<Res<'_, ScreenSize>>,
    ppu: Option<Res<'_, PixelsPerUnit>>,
    light2d_active: Option<Res<'_, Light2DActive>>,
    mut viewport: Option<ResMut<'_, Light2DViewport>>,
) {
    if light2d_active.is_none() {
        return;
    }
    let Some(viewport) = viewport.as_mut() else {
        return;
    };

    let screen = screen.as_deref().copied().unwrap_or_default();
    let ppu = ppu.as_deref().copied().unwrap_or_default();

    // Pick the active camera: highest priority wins; ties go to whichever
    // appears first in the query iteration order.
    let mut active: Option<(Camera2D, GlobalTransform2D)> = None;
    for (cam, transform) in cameras.iter() {
        if !cam.enabled {
            continue;
        }
        if active
            .as_ref()
            .map(|(c, _)| cam.priority > c.priority)
            .unwrap_or(true)
        {
            active = Some((*cam, *transform));
        }
    }

    let Some((cam, transform)) = active else {
        // No camera this frame; leave viewport at its last known value.
        return;
    };

    let rect = viewport_rect_from_transform(&cam, &transform, &screen, &ppu);
    let cam_pos = transform.position;
    let half_w = (rect.max.x - rect.min.x) * 0.5;
    let half_h = (rect.max.y - rect.min.y) * 0.5;

    viewport.world_rect = [rect.min.x, rect.min.y, rect.max.x, rect.max.y];
    viewport.cam_uniform = [cam_pos.x, cam_pos.y, half_w, half_h];
}

/// Register the viewport-prep system into `PreRender` under the label
/// `"PrepareLight2DViewport"`, ordered before `"PrepareLights2D"`.
/// Called from `SpritePlugin::build`.
pub(crate) fn register_light2d_viewport_system(app: &mut acacia_app::App) {
    app.schedule.add_system_to_set(
        acacia_ecs::Phase::PreRender,
        "PrepareLight2DViewport",
        prepare_light2d_viewport_system,
    );
    app.schedule.configure_set_order(
        acacia_ecs::Phase::PreRender,
        "PrepareLight2DViewport",
        "PrepareLights2D",
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::world::World;

    fn run_system(world: &mut World) {
        use acacia_ecs::{IntoSystem, System};

        let mut system = prepare_light2d_viewport_system.into_system();
        system.initialize(world);
        system.run(world);
    }

    #[test]
    fn no_op_without_light2d_active() {
        let mut world = World::new();
        world.insert_resource(Light2DViewport::default());
        // No Light2DActive inserted — system must be a silent no-op.
        run_system(&mut world);
        let vp = world.get_resource::<Light2DViewport>().unwrap();
        assert_eq!(vp.world_rect, [0.0; 4]);
        assert_eq!(vp.cam_uniform, [0.0; 4]);
    }

    #[test]
    fn no_op_without_camera() {
        let mut world = World::new();
        world.insert_resource(Light2DViewport::default());
        world.insert_resource(Light2DActive);
        world.insert_resource(ScreenSize {
            width: 800,
            height: 600,
        });
        world.insert_resource(PixelsPerUnit(100.0));
        // No Camera2D entity spawned.
        run_system(&mut world);
        let vp = world.get_resource::<Light2DViewport>().unwrap();
        assert_eq!(vp.world_rect, [0.0; 4]);
    }

    #[test]
    fn writes_viewport_for_active_camera() {
        use glam::Vec2;

        let mut world = World::new();
        world.register_component::<Camera2D>("Camera2D");
        world.register_component::<GlobalTransform2D>("GlobalTransform2D");
        world.insert_resource(Light2DViewport::default());
        world.insert_resource(Light2DActive);
        world.insert_resource(ScreenSize {
            width: 800,
            height: 600,
        });
        world.insert_resource(PixelsPerUnit(100.0));

        // Camera at (0, 0), zoom=1, ppu=100, 800x600 screen.
        // half_h = 600 / (2*100*1) = 3.0, aspect = 800/600 = 1.333
        // half_w = 3.0 * 1.333.. = 4.0
        // rect = [-4, -3, 4, 3]
        let entity = world.spawn();
        world.add_component(entity, Camera2D::default());
        world.add_component(
            entity,
            GlobalTransform2D {
                position: Vec2::ZERO,
                ..Default::default()
            },
        );

        run_system(&mut world);

        let vp = world
            .get_resource::<Light2DViewport>()
            .expect("Light2DViewport should be updated");

        let [min_x, min_y, max_x, max_y] = vp.world_rect;
        assert!((min_x - -4.0).abs() < 1e-4, "min_x={min_x}");
        assert!((min_y - -3.0).abs() < 1e-4, "min_y={min_y}");
        assert!((max_x - 4.0).abs() < 1e-4, "max_x={max_x}");
        assert!((max_y - 3.0).abs() < 1e-4, "max_y={max_y}");

        let [cx, cy, hw, hh] = vp.cam_uniform;
        assert!((cx - 0.0).abs() < 1e-4, "cam_x={cx}");
        assert!((cy - 0.0).abs() < 1e-4, "cam_y={cy}");
        assert!((hw - 4.0).abs() < 1e-4, "half_w={hw}");
        assert!((hh - 3.0).abs() < 1e-4, "half_h={hh}");
    }

    #[test]
    fn cam_uniform_matches_cam_position() {
        use glam::Vec2;

        let mut world = World::new();
        world.register_component::<Camera2D>("Camera2D");
        world.register_component::<GlobalTransform2D>("GlobalTransform2D");
        world.insert_resource(Light2DViewport::default());
        world.insert_resource(Light2DActive);
        world.insert_resource(ScreenSize {
            width: 800,
            height: 600,
        });
        world.insert_resource(PixelsPerUnit(100.0));

        let entity = world.spawn();
        world.add_component(entity, Camera2D::default());
        world.add_component(
            entity,
            GlobalTransform2D {
                position: Vec2::new(10.0, 20.0),
                ..Default::default()
            },
        );

        run_system(&mut world);

        let vp = world.get_resource::<Light2DViewport>().unwrap();
        let [cx, cy, _hw, _hh] = vp.cam_uniform;
        assert!((cx - 10.0).abs() < 1e-4, "cam_x should be 10, got {cx}");
        assert!((cy - 20.0).abs() < 1e-4, "cam_y should be 20, got {cy}");
    }
}
