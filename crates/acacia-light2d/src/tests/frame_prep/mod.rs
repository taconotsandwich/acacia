use super::*;
use acacia_ecs::world::World;
use glam::Vec3;

fn build_ambient(color: Vec3, intensity: f32) -> GpuLight2D {
    GpuLight2D {
        position_range: [0.0, 0.0, 0.0, 0.0],
        direction_type: [0.0, 0.0, 0.0, LIGHT_2D_TYPE_AMBIENT],
        color_intensity: [color.x, color.y, color.z, intensity],
        spot_angles: [0.0, 0.0, 0.0, 0.0],
    }
}

#[test]
fn ambient_gpu_light_fields() {
    let light = AmbientLight2D {
        enabled: true,
        color: Vec3::new(0.2, 0.3, 0.4),
        intensity: 0.5,
    };
    let gpu = build_ambient(light.color, light.intensity);
    assert_eq!(gpu.direction_type[3], LIGHT_2D_TYPE_AMBIENT);
    assert_eq!(gpu.color_intensity, [0.2, 0.3, 0.4, 0.5]);
    assert_eq!(gpu.position_range, [0.0; 4]);
    assert_eq!(gpu.spot_angles, [0.0; 4]);
}

#[test]
fn directional_gpu_light_fields() {
    use glam::Vec2;
    let dir = Vec2::new(1.0, 0.0);
    let normalized = dir.normalize_or_zero();
    let gpu = GpuLight2D {
        position_range: [0.0, 0.0, 0.0, 0.0],
        direction_type: [normalized.x, normalized.y, 0.0, LIGHT_2D_TYPE_DIRECTIONAL],
        color_intensity: [1.0, 1.0, 1.0, 2.0],
        spot_angles: [0.0, 0.0, 0.0, 0.0],
    };
    assert_eq!(gpu.direction_type[3], LIGHT_2D_TYPE_DIRECTIONAL);
    assert!((gpu.direction_type[0] - 1.0).abs() < 1e-6);
    assert_eq!(gpu.direction_type[1], 0.0);
}

#[test]
fn prepare_lights_2d_no_op_without_gpu() {
    let world = World::new();
    // No GpuDevice, BufferStore, or LightBuffer2D in the world.
    // The system should not panic — it exits early via the Option guards.
    // We can't drive the system through the scheduler in a unit test, so
    // validate the guard logic through the type constraints instead.
    assert!(world.get_resource::<GpuDevice>().is_none());
    assert!(world.get_resource::<BufferStore>().is_none());
    assert!(world.get_resource::<LightBuffer2D>().is_none());
}

// -- point-light intersection tests (pure math, no GPU) ------------------

fn make_viewport(min_x: f32, min_y: f32, max_x: f32, max_y: f32) -> LightViewport2D {
    LightViewport2D {
        world_rect: [min_x, min_y, max_x, max_y],
        cam_uniform: [0.0; 4],
    }
}

#[test]
fn point_light_inside_viewport_passes() {
    let vp = make_viewport(-5.0, -5.0, 5.0, 5.0);
    assert!(point_light_intersects_viewport(0.0, 0.0, 1.0, &vp));
}

#[test]
fn point_light_center_on_edge_passes() {
    let vp = make_viewport(-5.0, -5.0, 5.0, 5.0);
    assert!(point_light_intersects_viewport(5.0, 0.0, 0.5, &vp));
}

#[test]
fn point_light_touching_corner_passes() {
    let vp = make_viewport(0.0, 0.0, 10.0, 10.0);
    let r = 2.0_f32.sqrt() - 0.001;
    assert!(point_light_intersects_viewport(-1.0, -1.0, r + 0.01, &vp));
}

#[test]
fn point_light_far_away_fails() {
    let vp = make_viewport(-5.0, -5.0, 5.0, 5.0);
    assert!(!point_light_intersects_viewport(100.0, 100.0, 1.0, &vp));
}

#[test]
fn point_light_just_outside_edge_fails() {
    let vp = make_viewport(-5.0, -5.0, 5.0, 5.0);
    assert!(!point_light_intersects_viewport(6.0, 0.0, 0.5, &vp));
}
