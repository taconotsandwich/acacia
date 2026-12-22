use super::*;

#[test]
fn enclosing_child_picks_corner_octants() {
    let parent = Aabb3D::from_min_max(Vec3::splat(-1.0), Vec3::splat(1.0));
    let a = Aabb3D::from_min_max(Vec3::new(-0.9, -0.9, -0.9), Vec3::new(-0.1, -0.1, -0.1));
    assert_eq!(enclosing_child_index(&parent, &a), Some(0));
    let h = Aabb3D::from_min_max(Vec3::new(0.1, 0.1, 0.1), Vec3::new(0.9, 0.9, 0.9));
    assert_eq!(enclosing_child_index(&parent, &h), Some(7));
}

#[test]
fn enclosing_child_rejects_straddlers() {
    let parent = Aabb3D::from_min_max(Vec3::splat(-1.0), Vec3::splat(1.0));
    let crosses_x = Aabb3D::from_min_max(Vec3::new(-0.5, -0.5, -0.5), Vec3::new(0.5, -0.1, -0.1));
    assert!(enclosing_child_index(&parent, &crosses_x).is_none());
}

#[test]
fn enclosing_child_rejects_elements_reaching_past_the_parent() {
    let parent = Aabb3D::from_min_max(Vec3::splat(-1.0), Vec3::splat(1.0));
    let past_max = Aabb3D::from_min_max(Vec3::splat(0.5), Vec3::new(1.5, 0.9, 0.9));
    assert!(enclosing_child_index(&parent, &past_max).is_none());
    let past_min = Aabb3D::from_min_max(Vec3::new(-0.9, -1.5, -0.9), Vec3::splat(-0.5));
    assert!(enclosing_child_index(&parent, &past_min).is_none());
    let on_faces = Aabb3D::from_min_max(Vec3::splat(0.5), Vec3::splat(1.0));
    assert_eq!(enclosing_child_index(&parent, &on_faces), Some(7));
}

#[test]
fn enclosing_child_touches_center_resolves_left() {
    let parent = Aabb3D::from_min_max(Vec3::splat(-1.0), Vec3::splat(1.0));
    // max.x == center -> goes into the negative-x half.
    let touch = Aabb3D::from_min_max(Vec3::new(-0.5, -0.5, -0.5), Vec3::new(0.0, -0.1, -0.1));
    assert_eq!(enclosing_child_index(&parent, &touch), Some(0));
}

#[test]
fn child_bounds_cover_parent_disjointly() {
    let parent = Aabb3D::from_min_max(Vec3::splat(-2.0), Vec3::splat(2.0));
    let cs = child_bounds(&parent);
    let mut sum_vol = 0.0;
    for c in &cs {
        assert!(c.min.cmpge(parent.min).all());
        assert!(c.max.cmple(parent.max).all());
        sum_vol += c.volume();
    }
    assert!((sum_vol - parent.volume()).abs() < 1e-4);
}
