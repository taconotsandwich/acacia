use alloc::vec;

use acacia_core::{Vector2, Vector3};
use acacia_script_host::test_harness::ScriptHarness;

use crate::{Spline2D, Spline3D, SplinePoint2D, SplinePoint3D};

fn spline2d() -> Spline2D {
    let points = [Vector2::ZERO, Vector2::new(3.0, 0.0), Vector2::new(3.0, 4.0)].map(|position| SplinePoint2D {
        position,
        ..SplinePoint2D::default()
    });
    Spline2D::default().with_points(points.to_vec()).expect("finite points")
}

fn spline3d() -> Spline3D {
    let points = vec![
        SplinePoint3D {
            position: Vector3::new(1.0, 2.0, 3.0),
            roll: 0.5,
            ..SplinePoint3D::default()
        },
        SplinePoint3D {
            position: Vector3::new(-4.0, 0.0, 6.0),
            ..SplinePoint3D::default()
        },
    ];
    Spline3D::default()
        .with_points(points)
        .expect("finite points")
        .with_closed(true)
}

#[test]
fn of_copies_the_spline_a_node_carries() {
    let mut harness = ScriptHarness::new();
    let flat = harness.spawn();
    harness.add_component(flat, spline2d());
    let solid = harness.spawn();
    harness.add_component(solid, spline3d());

    let found = harness.ctx(flat, |ctx| (Spline2D::of(ctx, flat), Spline3D::of(ctx, solid)));

    assert_eq!(found, (Some(spline2d()), Some(spline3d())));
}

#[test]
fn an_edited_copy_leaves_the_component_as_it_was() {
    let mut harness = ScriptHarness::new();
    let node = harness.spawn();
    harness.add_component(node, spline2d());
    harness.add_component(node, spline3d());

    let stored = harness.ctx(node, |ctx| {
        let flat = Spline2D::of(ctx, node)
            .expect("the node has a 2D spline")
            .with_closed(true);
        let solid = Spline3D::of(ctx, node)
            .expect("the node has a 3D spline")
            .with_closed(false);
        assert!(flat.closed() && !solid.closed());
        (Spline2D::of(ctx, node), Spline3D::of(ctx, node))
    });

    assert_eq!(stored, (Some(spline2d()), Some(spline3d())));
}

#[test]
fn of_is_none_on_a_node_without_a_spline_or_a_dead_one() {
    let mut harness = ScriptHarness::new();
    let bare = harness.spawn();
    let gone = harness.spawn();
    harness.add_component(gone, spline2d());
    harness.add_component(gone, spline3d());
    harness.destroy(gone);

    let found = harness.ctx(bare, |ctx| {
        [bare, gone].map(|node| (Spline2D::of(ctx, node), Spline3D::of(ctx, node)))
    });

    assert_eq!(found, [(None, None), (None, None)]);
}
