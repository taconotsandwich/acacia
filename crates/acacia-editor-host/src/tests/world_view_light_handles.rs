use acacia_core::Entity;
use acacia_ecs::World;
use glam::Vec3;

use super::{LightDrag, LightHandle};

fn close(value: Option<f32>, expected: f32) -> bool {
    value.is_some_and(|value| (value - expected).abs() < 1.0e-4)
}

#[test]
fn a_radius_drag_measures_from_the_centre_in_its_plane() {
    let drag = LightDrag::Radius {
        center: Vec3::new(1.0, 2.0, 0.0),
        normal: Vec3::Z,
    };
    // A ray down -Z through (4, 6) crosses the plane 5 units from the centre.
    let value = drag.value(Vec3::new(4.0, 6.0, 10.0), Vec3::NEG_Z);
    assert!(close(value, 5.0), "{value:?}");
    // Along the plane it never crosses it, and behind the ray it does not count.
    assert_eq!(drag.value(Vec3::new(4.0, 6.0, 10.0), Vec3::X), None);
    assert_eq!(drag.value(Vec3::new(4.0, 6.0, 10.0), Vec3::Z), None);
}

#[test]
fn a_reach_drag_follows_the_axis_point_nearest_the_ray() {
    let drag = LightDrag::Reach {
        origin: Vec3::new(0.0, 1.0, 0.0),
        axis: Vec3::X,
    };
    // A ray down -Y through x = 3 passes nearest the axis 3 units along it.
    let value = drag.value(Vec3::new(3.0, 5.0, 2.0), Vec3::NEG_Y);
    assert!(close(value, 3.0), "{value:?}");
    // Behind the origin the reach is negative.
    let value = drag.value(Vec3::new(-2.0, 5.0, 0.0), Vec3::NEG_Y);
    assert!(close(value, -2.0), "{value:?}");
    // A ray along the axis has no single nearest point.
    assert_eq!(drag.value(Vec3::new(0.0, 1.0, 5.0), Vec3::X), None);
}

#[test]
fn an_angle_drag_measures_from_the_axis_on_either_side() {
    let drag = LightDrag::Angle {
        origin: Vec3::ZERO,
        axis: Vec3::Z,
        side: Vec3::Y,
    };
    // The plane holding Z and Y is x = 0; a ray down -X through (y, z) = (1, 1)
    // sits 45 degrees off the axis, and so does its mirror below.
    let value = drag.value(Vec3::new(5.0, 1.0, 1.0), Vec3::NEG_X);
    assert!(close(value, std::f32::consts::FRAC_PI_4), "{value:?}");
    let value = drag.value(Vec3::new(5.0, -1.0, 1.0), Vec3::NEG_X);
    assert!(close(value, std::f32::consts::FRAC_PI_4), "{value:?}");
    // Behind the origin the angle passes a right angle.
    let value = drag.value(Vec3::new(5.0, 1.0, -1.0), Vec3::NEG_X);
    assert!(close(value, 3.0 * std::f32::consts::FRAC_PI_4), "{value:?}");
    assert_eq!(drag.value(Vec3::new(5.0, 1.0, 1.0), Vec3::Y), None);
}

fn write_nothing(_world: &mut World, _entity: Entity, _value: f32) {}

#[test]
fn a_handle_keeps_its_value_inside_its_bounds() {
    let handle = LightHandle {
        component: "TestLight",
        field: "range",
        value: 2.0,
        min: 1.0,
        max: 4.0,
        at: Vec3::X * 2.0,
        drag: LightDrag::Reach {
            origin: Vec3::ZERO,
            axis: Vec3::X,
        },
        write: write_nothing,
    };
    let down = Vec3::NEG_Y;
    assert!(close(handle.value_along(Vec3::new(3.0, 1.0, 0.0), down), 3.0));
    assert!(close(handle.value_along(Vec3::new(9.0, 1.0, 0.0), down), 4.0));
    assert!(close(handle.value_along(Vec3::new(0.5, 1.0, 0.0), down), 1.0));
    assert_eq!(handle.value_along(Vec3::ZERO, Vec3::X), None);
}
