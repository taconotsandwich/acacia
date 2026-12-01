use super::*;

#[test]
fn ray_intersection_maps_3d_ray_onto_world_space_canvas() {
    let pixels_per_unit = 100.0_f32;
    let world_width = 2.0_f32;
    let world_height = 1.0_f32;
    let canvas_world = Mat4::IDENTITY;
    let local_from_px = Mat4::from_cols_array(&[
        1.0 / pixels_per_unit,
        0.0,
        0.0,
        0.0,
        0.0,
        -1.0 / pixels_per_unit,
        0.0,
        0.0,
        0.0,
        0.0,
        1.0,
        0.0,
        -world_width * 0.5,
        world_height * 0.5,
        0.0,
        1.0,
    ]);
    let world_to_canvas = (canvas_world * local_from_px).inverse();
    let center = intersect_world_ray_canvas(
        canvas_world,
        world_to_canvas,
        Vec3::new(0.0, 0.0, 2.0),
        Vec3::new(0.0, 0.0, -1.0),
    )
    .expect("front-facing ray intersects plane");
    assert!((center[0] - 100.0).abs() < 1e-4);
    assert!((center[1] - 50.0).abs() < 1e-4);

    let quadrant = intersect_world_ray_canvas(
        canvas_world,
        world_to_canvas,
        Vec3::new(0.5, 0.25, 2.0),
        Vec3::new(0.0, 0.0, -1.0),
    )
    .expect("offset ray intersects plane");
    assert!((quadrant[0] - 150.0).abs() < 1e-4);
    assert!((quadrant[1] - 25.0).abs() < 1e-4);

    // Ray pointing away from plane returns None
    assert!(
        intersect_world_ray_canvas(
            canvas_world,
            world_to_canvas,
            Vec3::new(0.0, 0.0, 2.0),
            Vec3::new(0.0, 0.0, 1.0),
        )
        .is_none()
    );
}
