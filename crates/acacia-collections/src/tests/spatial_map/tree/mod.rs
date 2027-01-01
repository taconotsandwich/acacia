use super::*;
use crate::space::{Space2D, Space3D};
use acacia_core::engine::{ToGlam, rect_between};
use acacia_core::{Aabb3D, Rect, Vector2, Vector3};

#[test]
fn enclosing_child_picks_corner_octants() {
    let parent = Aabb3D::from_min_max(Vector3::splat(-1.0), Vector3::splat(1.0));
    let a = Aabb3D::from_min_max(Vector3::new(-0.9, -0.9, -0.9), Vector3::new(-0.1, -0.1, -0.1));
    assert_eq!(enclosing_child_index::<Space3D>(&parent, &a), Some(0));
    let h = Aabb3D::from_min_max(Vector3::new(0.1, 0.1, 0.1), Vector3::new(0.9, 0.9, 0.9));
    assert_eq!(enclosing_child_index::<Space3D>(&parent, &h), Some(7));
}

#[test]
fn enclosing_child_rejects_straddlers() {
    let parent = Aabb3D::from_min_max(Vector3::splat(-1.0), Vector3::splat(1.0));
    let crosses_x = Aabb3D::from_min_max(Vector3::new(-0.5, -0.5, -0.5), Vector3::new(0.5, -0.1, -0.1));
    assert!(enclosing_child_index::<Space3D>(&parent, &crosses_x).is_none());
}

#[test]
fn enclosing_child_rejects_elements_reaching_past_the_parent() {
    let parent = Aabb3D::from_min_max(Vector3::splat(-1.0), Vector3::splat(1.0));
    let past_max = Aabb3D::from_min_max(Vector3::splat(0.5), Vector3::new(1.5, 0.9, 0.9));
    assert!(enclosing_child_index::<Space3D>(&parent, &past_max).is_none());
    let past_min = Aabb3D::from_min_max(Vector3::new(-0.9, -1.5, -0.9), Vector3::splat(-0.5));
    assert!(enclosing_child_index::<Space3D>(&parent, &past_min).is_none());
    let on_faces = Aabb3D::from_min_max(Vector3::splat(0.5), Vector3::splat(1.0));
    assert_eq!(enclosing_child_index::<Space3D>(&parent, &on_faces), Some(7));
}

#[test]
fn enclosing_child_touches_center_resolves_left() {
    let parent = Aabb3D::from_min_max(Vector3::splat(-1.0), Vector3::splat(1.0));
    // max.x == center -> goes into the negative-x half.
    let touch = Aabb3D::from_min_max(Vector3::new(-0.5, -0.5, -0.5), Vector3::new(0.0, -0.1, -0.1));
    assert_eq!(enclosing_child_index::<Space3D>(&parent, &touch), Some(0));
}

#[test]
fn child_bounds_cover_parent_disjointly() {
    let parent = Aabb3D::from_min_max(Vector3::splat(-2.0), Vector3::splat(2.0));
    let cs: Vec<Aabb3D> = (0..8).map(|index| child_bounds::<Space3D>(&parent, index)).collect();
    let mut sum_vol = 0.0;
    for c in &cs {
        assert!(c.min().to_glam().cmpge(parent.min().to_glam()).all());
        assert!(c.max().to_glam().cmple(parent.max().to_glam()).all());
        sum_vol += c.volume();
    }
    assert!((sum_vol - parent.volume()).abs() < 1e-4);
}

#[test]
fn quadrants_split_a_rect_at_its_center() {
    let parent = Rect::from_min_max(Vector2::new(-2.0, 0.0), Vector2::new(2.0, 8.0));
    let quadrants: Vec<Rect> = (0..4).map(|index| child_bounds::<Space2D>(&parent, index)).collect();
    assert_eq!(
        quadrants,
        vec![
            Rect::from_min_max(Vector2::new(-2.0, 0.0), Vector2::new(0.0, 4.0)),
            Rect::from_min_max(Vector2::new(0.0, 0.0), Vector2::new(2.0, 4.0)),
            Rect::from_min_max(Vector2::new(-2.0, 4.0), Vector2::new(0.0, 8.0)),
            Rect::from_min_max(Vector2::new(0.0, 4.0), Vector2::new(2.0, 8.0)),
        ]
    );
    let upper_right = Rect::from_min_max(Vector2::new(0.5, 5.0), Vector2::new(1.5, 7.0));
    assert_eq!(enclosing_child_index::<Space2D>(&parent, &upper_right), Some(3));
    let straddles_y = Rect::from_min_max(Vector2::new(0.5, 3.0), Vector2::new(1.5, 5.0));
    assert_eq!(enclosing_child_index::<Space2D>(&parent, &straddles_y), None);
}

#[test]
fn a_box_is_divisible_while_its_center_lies_strictly_inside_on_some_axis() {
    let unit = Aabb3D::from_min_max(Vector3::ZERO, Vector3::ONE);
    assert!(divisible::<Space3D>(&unit));
    let flat = Aabb3D::from_min_max(Vector3::ZERO, Vector3::new(0.0, 1.0, 0.0));
    assert!(divisible::<Space3D>(&flat));

    let point = Aabb3D::from_min_max(Vector3::splat(3.0), Vector3::splat(3.0));
    assert!(!divisible::<Space3D>(&point));
    let next = f32::from_bits(3.0_f32.to_bits() + 1);
    let one_ulp = Aabb3D::from_min_max(Vector3::splat(3.0), Vector3::splat(next));
    assert!(!divisible::<Space3D>(&one_ulp));

    let overflowing = Aabb3D::from_min_max(Vector3::splat(2.0e38), Vector3::splat(3.0e38));
    assert!(!divisible::<Space3D>(&overflowing));
    let wide = rect_between(
        Vector2::new(-3.0e38, 0.0).to_glam(),
        Vector2::new(3.0e38, 0.0).to_glam(),
    );
    assert!(!divisible::<Space2D>(&wide));
}
