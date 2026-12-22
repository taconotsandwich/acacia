use super::*;

#[test]
fn obstacle_helpers_stage_shapes_and_clear_every_input() {
    let mut builder = NavMeshBuilder3D::new().with_progress_callback(Box::new(|_| {}));
    builder.add_surface(BakeSurface::default());
    builder.add_obstacle_box(Vec3::new(1.0, 2.0, 3.0), Vec3::new(4.0, 5.0, 6.0), 0.5);
    builder.add_obstacle_cylinder(Vec3::new(7.0, 8.0, 9.0), 10.0, 11.0);
    builder.add_off_mesh_link(OffMeshLink::default());
    builder.add_area_modifier(BakeAreaModifier {
        area: NavAreaId(2),
        shape: AreaModifierShape::default(),
        transform_pos: Vec3::ZERO,
        transform_rot: Quat::IDENTITY,
    });

    assert!(matches!(
        builder.obstacles[0].shape,
        ObstacleShape3D::Box { half_extents } if half_extents == Vec3::new(4.0, 5.0, 6.0)
    ));
    assert_eq!(builder.obstacles[0].transform.0, Vec3::new(1.0, 2.0, 3.0));
    assert_eq!(builder.obstacles[0].transform.1, Quat::from_rotation_y(0.5));
    assert!(matches!(
        builder.obstacles[1].shape,
        ObstacleShape3D::Cylinder {
            radius: 11.0,
            height: 10.0
        }
    ));
    assert_eq!(
        builder.obstacles[1].transform,
        (Vec3::new(7.0, 8.0, 9.0), Quat::IDENTITY)
    );

    builder.clear();
    assert!(builder.surfaces.is_empty());
    assert!(builder.obstacles.is_empty());
    assert!(builder.off_mesh_links.is_empty());
    assert!(builder.area_modifiers.is_empty());
    assert!(builder.progress.is_some());
}

#[test]
fn bake_area_modifier_from_bounds_builds_axis_aligned_box() {
    let modifier = BakeAreaModifier::from_bounds(Vec3::new(2.0, -1.0, 4.0), Vec3::new(-2.0, 3.0, 10.0), NavAreaId(5));
    assert_eq!(modifier.area, NavAreaId(5));
    assert_eq!(
        modifier.shape,
        AreaModifierShape::Box {
            half_extents: Vec3::new(2.0, 2.0, 3.0),
        }
    );
    assert_eq!(modifier.transform_pos, Vec3::new(0.0, 1.0, 7.0));
    assert_eq!(modifier.transform_rot, Quat::IDENTITY);
}
