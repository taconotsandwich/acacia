use acacia_script_host::test_harness::ScriptHarness;

use super::{forward_animation, loaded_handle};
use crate::Animator2D;

#[test]
fn of_finds_the_animator_and_writes_through_to_it() {
    let mut harness = ScriptHarness::new();
    let node = harness.spawn();
    harness.add_component(node, Animator2D::new(loaded_handle(forward_animation(4, 0.1, 0))));

    let speed = harness.ctx(node, |ctx| {
        Animator2D::of(ctx, node)
            .expect("the node has an animator")
            .set_speed(2.0);
        ctx.get_on::<Animator2D>(node).map(|animator| animator.speed())
    });

    assert_eq!(speed, Some(2.0));
}

#[test]
fn of_is_none_on_a_node_without_an_animator() {
    let mut harness = ScriptHarness::new();
    let animated = harness.spawn();
    harness.add_component(animated, Animator2D::new(loaded_handle(forward_animation(4, 0.1, 0))));
    let bare = harness.spawn();
    let dead = harness.spawn();
    harness.destroy(dead);

    let found = harness.ctx(bare, |ctx| [bare, dead].map(|node| Animator2D::of(ctx, node).is_some()));

    assert_eq!(found, [false, false]);
}
