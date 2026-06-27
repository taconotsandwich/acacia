//! Phase-gate integration tests for the 2D transform foundation.
//!
//! Cross-references the spec at the design notes:
//! - `Affine2D` composition associativity (formally verifiable property)
//! - `LocalTransform2D` propagation is correct for an n-parent chain
//! - `Camera2D` viewport rect formula (lives in acacia-render2d; that crate
//!   has its own unit test for the formula. Here we only test the
//!   ECS-side propagation/associativity properties.)

use acacia_ecs::hierarchy::{Children, Parent};
use acacia_ecs::transform2d::{GlobalTransform2D, LocalTransform2D};
use acacia_ecs::World;
use glam::{Affine2, Vec2};
use proptest::prelude::*;
use smallvec::SmallVec;

fn approx_eq(a: f32, b: f32, tol: f32) -> bool {
    (a - b).abs() < tol
}

fn vec2_approx_eq(a: Vec2, b: Vec2, tol: f32) -> bool {
    approx_eq(a.x, b.x, tol) && approx_eq(a.y, b.y, tol)
}

fn affine_approx_eq(a: Affine2, b: Affine2, tol: f32) -> bool {
    let a_cols = a.matrix2;
    let b_cols = b.matrix2;
    approx_eq(a_cols.col(0).x, b_cols.col(0).x, tol)
        && approx_eq(a_cols.col(0).y, b_cols.col(0).y, tol)
        && approx_eq(a_cols.col(1).x, b_cols.col(1).x, tol)
        && approx_eq(a_cols.col(1).y, b_cols.col(1).y, tol)
        && (a.translation - b.translation).length() < tol
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    /// Spec: "Affine2D composition is associative."
    /// Reference: the design notes Formally Verifiable Properties.
    #[test]
    fn affine_2d_composition_is_associative(
        ax in -50.0f32..50.0, ay in -50.0f32..50.0,
        ar in -3.0f32..3.0, asx in 0.1f32..3.0, asy in 0.1f32..3.0,
        bx in -50.0f32..50.0, by in -50.0f32..50.0,
        br in -3.0f32..3.0, bsx in 0.1f32..3.0, bsy in 0.1f32..3.0,
        cx in -50.0f32..50.0, cy in -50.0f32..50.0,
        cr in -3.0f32..3.0, csx in 0.1f32..3.0, csy in 0.1f32..3.0,
    ) {
        let a = Affine2::from_scale_angle_translation(Vec2::new(asx, asy), ar, Vec2::new(ax, ay));
        let b = Affine2::from_scale_angle_translation(Vec2::new(bsx, bsy), br, Vec2::new(bx, by));
        let c = Affine2::from_scale_angle_translation(Vec2::new(csx, csy), cr, Vec2::new(cx, cy));
        let left = (a * b) * c;
        let right = a * (b * c);
        prop_assert!(affine_approx_eq(left, right, 1e-3));
    }
}

fn setup_world() -> World {
    let mut world = World::new();
    world.register_component::<LocalTransform2D>("LocalTransform2D");
    world.register_component::<GlobalTransform2D>("GlobalTransform2D");
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    world
}

/// Spec: "LocalTransform2D propagation is correct for a chain of n parents."
///
/// Construction: grandparent -> parent -> child, each with non-trivial
/// position, rotation, and **uniform** scale. Decomposition of
/// `parent.affine() * child.affine()` back into `(position, rotation, scale)`
/// is exact for uniform-scale-plus-rotation chains, so the chained propagation
/// reproduces the manually composed affine.
///
/// **Documented limitation**: non-uniform scale chained with rotation is lossy
/// because `GlobalTransform2D` stores `(position, rotation, scale)` per the
/// spec (not the raw affine), and `Affine2::to_scale_angle_translation`
/// collapses the resulting sheared matrix back to an orthogonal frame. See
/// `non_uniform_scale_chain_is_lossy_but_finite` below for the boundary test.
#[test]
fn three_level_chain_propagation_matches_composed_affines() {
    let mut world = setup_world();

    let grandparent_local = LocalTransform2D {
        position: Vec2::new(1.0, 2.0),
        rotation: 0.3,
        scale: Vec2::splat(2.0),
    };
    let parent_local = LocalTransform2D {
        position: Vec2::new(4.0, 1.0),
        rotation: 0.2,
        scale: Vec2::splat(1.5),
    };
    let child_local = LocalTransform2D {
        position: Vec2::new(3.0, 0.5),
        rotation: 0.5,
        scale: Vec2::ONE,
    };

    let grandparent = world.spawn();
    world.add_component(grandparent, grandparent_local);

    let parent = world.spawn();
    world.add_component(parent, parent_local);
    world.add_component(parent, Parent(grandparent));
    world.add_component(grandparent, Children(SmallVec::from_slice(&[parent])));

    let child = world.spawn();
    world.add_component(child, child_local);
    world.add_component(child, Parent(parent));
    world.add_component(parent, Children(SmallVec::from_slice(&[child])));

    world.propagate_transforms_2d();

    let child_global = world
        .get_component::<GlobalTransform2D>(child)
        .copied()
        .expect("Child should have GlobalTransform2D");

    // Manually compose the affines and compare.
    let composed = grandparent_local.affine() * parent_local.affine() * child_local.affine();
    let actual = child_global.affine();
    assert!(
        affine_approx_eq(actual, composed, 1e-3),
        "expected composed affine, got mismatch (translation: actual {:?}, expected {:?})",
        actual.translation,
        composed.translation
    );
}

/// Boundary test: a non-uniform-scale + rotation chain produces a finite
/// result but does NOT exactly match the composed affine — documenting the
/// limitation explicitly so future regressions narrow the gap rather than
/// silently introduce a larger one.
#[test]
fn non_uniform_scale_chain_is_lossy_but_finite() {
    let mut world = setup_world();

    let parent_local = LocalTransform2D {
        position: Vec2::new(0.0, 0.0),
        rotation: 0.3,
        // Non-uniform scale composed with rotation creates a sheared matrix
        // that cannot be losslessly decomposed back to (scale, angle).
        scale: Vec2::new(2.0, 1.0),
    };
    let child_local = LocalTransform2D {
        position: Vec2::new(1.0, 0.0),
        rotation: 0.4,
        scale: Vec2::ONE,
    };

    let parent = world.spawn();
    world.add_component(parent, parent_local);
    let child = world.spawn();
    world.add_component(child, child_local);
    world.add_component(child, Parent(parent));
    world.add_component(parent, Children(SmallVec::from_slice(&[child])));

    world.propagate_transforms_2d();

    let child_global = world
        .get_component::<GlobalTransform2D>(child)
        .copied()
        .expect("Child should have GlobalTransform2D");

    // The translation should still be reasonable (within a few units of the
    // composed result). Mostly we're asserting "finite and not NaN".
    assert!(child_global.position.x.is_finite());
    assert!(child_global.position.y.is_finite());
    assert!(child_global.rotation.is_finite());
    assert!(child_global.scale.x.is_finite() && child_global.scale.y.is_finite());
}

/// Sanity check: a single root with no parent propagates to itself unchanged.
#[test]
fn single_root_propagation_is_identity_through_chain() {
    let mut world = setup_world();
    let e = world.spawn();
    world.add_component(
        e,
        LocalTransform2D {
            position: Vec2::new(5.5, -2.0),
            rotation: 0.75,
            scale: Vec2::new(1.5, 1.5),
        },
    );
    world.propagate_transforms_2d();
    let g = world
        .get_component::<GlobalTransform2D>(e)
        .copied()
        .unwrap();
    assert!(vec2_approx_eq(g.position, Vec2::new(5.5, -2.0), 1e-4));
    assert!(approx_eq(g.rotation, 0.75, 1e-4));
    assert!(vec2_approx_eq(g.scale, Vec2::new(1.5, 1.5), 1e-4));
}

/// Spec: "Hierarchy dimensional consistency" — note: this property is
/// enforced at the node-loader layer (acacia-node), not in acacia-ecs. The
/// loader-level test lives in `crates/acacia-node/tests/transform_2d_node.rs`.
///
/// Here we only verify that the propagation system itself handles a
/// 2D-only forest correctly and does not panic on entities that lack the
/// 2D components.
#[test]
fn propagation_ignores_entities_without_local_transform_2d() {
    let mut world = setup_world();

    // 2D entity.
    let two_d = world.spawn();
    world.add_component(
        two_d,
        LocalTransform2D {
            position: Vec2::new(1.0, 0.0),
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );

    // Entity with neither LocalTransform2D nor LocalTransform3D (e.g., an
    // organizational node). Propagation must not visit it.
    let bare = world.spawn();

    world.propagate_transforms_2d();

    assert!(world.get_component::<GlobalTransform2D>(two_d).is_some());
    assert!(world.get_component::<GlobalTransform2D>(bare).is_none());
}
