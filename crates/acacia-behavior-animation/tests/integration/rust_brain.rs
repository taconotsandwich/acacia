//! The animation tasks under the `AgentBrain` of a Rust script.

use acacia_animation2d::SpriteAnimator;
use acacia_behavior::script::{AgentBrain, LeafProvider, LeafTable, TaskTarget};
use acacia_core::AssetRef;
use acacia_core::playback::PlaybackResult;
use acacia_script_host::test_harness::ScriptHarness;
use acacia_script_rs::script::{OnDestroy, ScriptCtx, Update, script};

use super::fixture::{KEY, Value};
use super::sprite_scene::animated;
use super::tasks::play_sprite;

/// The target the dancer's graph names.
const PARTNER: TaskTarget = TaskTarget::new(7);

/// A graph of engine tasks alone leaves nothing to its brain.
#[derive(Clone, Default)]
struct NoLeaves;

impl LeafProvider for NoLeaves {
    fn bind_leaves(_: &mut LeafTable<Self>) {}
}

#[script]
#[derive(Clone, Default)]
struct Dancer {
    brain: AgentBrain<NoLeaves>,
}

impl Update for Dancer {
    fn update(&mut self, cx: &mut ScriptCtx) {
        self.brain.update(cx);
    }
}

impl OnDestroy for Dancer {
    fn on_destroy(&mut self, cx: &mut ScriptCtx) {
        self.brain.on_destroy(cx);
    }
}

#[test]
fn a_rust_brain_plays_a_clip_on_the_target_it_binds_until_its_script_ends() {
    let (mut scene, partner, clip) = animated(8);
    let before = scene.sprite_current(partner);
    let play = play_sprite(clip, KEY).with("Target", Value::Id(PARTNER.value()));
    let graph = scene.graph_asset(&play.into());
    let mut harness = ScriptHarness::from_app(scene.app);
    let dancer = harness.spawn();
    harness.attach(dancer, Dancer::default());
    harness.script::<Dancer, _>(dancer, |dancer, cx| {
        dancer
            .brain
            .bind_target(PARTNER, partner)
            .expect("a named target binds");
        dancer
            .brain
            .set_graph(cx, AssetRef::new(graph), false)
            .expect("the graph binds");
    });

    harness.update();

    let playing = harness.ctx(partner, |cx| {
        cx.get::<SpriteAnimator>()
            .expect("the partner is animated")
            .current_playback()
    });
    assert_ne!(playing, before);
    let result = |harness: &mut ScriptHarness| {
        harness.ctx(partner, |cx| {
            let animator = cx.get::<SpriteAnimator>().expect("the partner is animated");
            animator.query_playback(playing).result
        })
    };
    assert_eq!(result(&mut harness), PlaybackResult::Active);

    harness.destroy(dancer);
    assert_eq!(result(&mut harness), PlaybackResult::Unknown);
}
