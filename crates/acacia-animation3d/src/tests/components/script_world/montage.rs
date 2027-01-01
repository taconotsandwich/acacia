use acacia_core::playback::{
    PlaybackContribution, PlaybackHandle, PlaybackOwner, PlaybackResult, PlaybackStatus, PlaybackStop,
};
use acacia_core::{AssetId, AssetRef, Entity};
use acacia_curve::Ease;
use acacia_loader::{AssetServer, Handle};
use acacia_script_host::ctx::{Assets, ScriptCtx};
use acacia_script_host::test_harness::ScriptHarness;

use super::animator;
use crate::components::Animator3D;
use crate::engine;
use crate::montage::BlendParams;
use crate::montage::Montage3D;
use crate::montage::Montage3DLoader;
use crate::montage::MontageInterruption;
use acacia_animation_core::{AnimationPlayError, MontageSectionError, SlotReplacement};

const SLOT: &str = "UpperBody";

fn montage(replacement: SlotReplacement) -> Montage3D {
    let blend = || BlendParams {
        duration: 0.0,
        curve: Ease::Linear,
    };
    let section = |name: &str, next: Option<&str>| {
        engine::montage_section_new(
            name.to_string(),
            AssetId::NIL.into(),
            0.0,
            1.0,
            next.map(str::to_string),
            1.0,
            Vec::new(),
        )
    };
    engine::montage_new(
        SLOT.to_string(),
        vec![section("Intro", Some("Outro")), section("Outro", None)],
        2.0,
        blend(),
        blend(),
        0.0,
        false,
        MontageInterruption {
            replacement,
            on_owner_exit: PlaybackStop::BlendOut,
        },
    )
}

/// A node with an animator, and two loaded montages on one slot: one authored
/// to blend out what holds the slot, one authored to reject a play while the
/// slot is held.
struct Scene {
    harness: ScriptHarness,
    node: Entity,
    blend_out: AssetId,
    reject: AssetId,
    _loaded: [Handle<Montage3D>; 2],
}

fn scene() -> Scene {
    let mut server = AssetServer::new();
    server.register_loader(Montage3DLoader);
    let blend_out = AssetId::new();
    let reject = AssetId::new();
    let loaded = [
        crate::test_assets::load(&mut server, blend_out, &montage(SlotReplacement::BlendOut)),
        crate::test_assets::load(&mut server, reject, &montage(SlotReplacement::Reject)),
    ];
    let mut harness = ScriptHarness::new();
    harness.insert_resource(server);
    let node = harness.spawn();
    harness.add_component(node, animator());
    Scene {
        harness,
        node,
        blend_out,
        reject,
        _loaded: loaded,
    }
}

fn play(ctx: &mut ScriptCtx<'_>, node: Entity, id: AssetId, replacement: SlotReplacement) -> Option<PlaybackHandle> {
    let montage = Assets::load(ctx, AssetRef::<Montage3D>::new(id)).expect("the catalog files the montage");
    Animator3D::of(ctx, node)?
        .play_montage(&montage, replacement, 1.0, PlaybackOwner::NONE, PlaybackStop::BlendOut)
        .ok()
}

fn play_authored(ctx: &mut ScriptCtx<'_>, node: Entity, id: AssetId) -> Option<PlaybackHandle> {
    let montage = Assets::load(ctx, AssetRef::<Montage3D>::new(id)).expect("the catalog files the montage");
    Animator3D::of(ctx, node)?
        .play_montage_authored(&montage, 1.0, PlaybackOwner::NONE)
        .ok()
}

fn status(ctx: &ScriptCtx<'_>, node: Entity, handle: PlaybackHandle) -> PlaybackStatus {
    ctx.get_on::<Animator3D>(node)
        .map(|animator| animator.query_playback(handle))
        .unwrap_or(PlaybackStatus::UNKNOWN)
}

fn slot_held(ctx: &ScriptCtx<'_>, node: Entity) -> bool {
    ctx.get_on::<Animator3D>(node)
        .is_some_and(|animator| engine::animator_is_montage_active(&animator, SLOT))
}

#[test]
fn a_played_montage_holds_its_slot_and_answers_through_its_handle() {
    let mut scene = scene();
    let (node, id) = (scene.node, scene.blend_out);

    let (playback, held) = scene.harness.ctx(node, |ctx| {
        let playback = play(ctx, node, id, SlotReplacement::Reject).expect("the montage is loaded");
        (status(ctx, node, playback), slot_held(ctx, node))
    });

    assert_eq!(
        playback,
        PlaybackStatus {
            result: PlaybackResult::Active,
            contribution: PlaybackContribution::Active,
        }
    );
    assert!(held);
}

#[test]
fn a_speed_that_is_not_finite_plays_nothing() {
    let mut scene = scene();
    let (node, id) = (scene.node, scene.blend_out);

    let (refused, held) = scene.harness.ctx(node, |ctx| {
        let montage = Assets::load(ctx, AssetRef::<Montage3D>::new(id)).expect("the catalog files the montage");
        let animator = Animator3D::of(ctx, node).expect("the node has an animator");
        let refused = [f32::NAN, f32::INFINITY].map(|speed| {
            animator.play_montage(
                &montage,
                SlotReplacement::Cut,
                speed,
                PlaybackOwner::NONE,
                PlaybackStop::BlendOut,
            )
        });
        (refused, slot_held(ctx, node))
    });

    assert_eq!(refused, [Err(AnimationPlayError::InvalidSpeed); 2]);
    assert!(!held);
}

#[test]
fn the_replacement_a_play_names_decides_who_keeps_the_slot() {
    let mut scene = scene();
    let (node, id) = (scene.node, scene.blend_out);

    let (first, refused, replacing) = scene.harness.ctx(node, |ctx| {
        let first = play(ctx, node, id, SlotReplacement::Reject).expect("the montage is loaded");
        let refused = play(ctx, node, id, SlotReplacement::Reject).expect("the montage is loaded");
        let refused_status = status(ctx, node, refused);
        let replacing = play(ctx, node, id, SlotReplacement::Cut).expect("the montage is loaded");
        (status(ctx, node, first), refused_status, status(ctx, node, replacing))
    });

    assert_eq!(refused.result, PlaybackResult::Rejected);
    assert_eq!(first.result, PlaybackResult::Interrupted);
    assert_eq!(first.contribution, PlaybackContribution::None);
    assert_eq!(replacing.result, PlaybackResult::Active);
}

#[test]
fn an_authored_play_takes_the_replacement_authored_on_its_montage() {
    let mut scene = scene();
    let (node, blend_out, reject) = (scene.node, scene.blend_out, scene.reject);

    let (first, refused, replacing) = scene.harness.ctx(node, |ctx| {
        let first = play_authored(ctx, node, blend_out).expect("the montage is loaded");
        let refused = play_authored(ctx, node, reject).expect("the montage is loaded");
        let refused_status = status(ctx, node, refused);
        let replacing = play_authored(ctx, node, blend_out).expect("the montage is loaded");
        (status(ctx, node, first), refused_status, status(ctx, node, replacing))
    });

    assert_eq!(refused.result, PlaybackResult::Rejected);
    assert_eq!(
        first,
        PlaybackStatus {
            result: PlaybackResult::Interrupted,
            contribution: PlaybackContribution::Outgoing,
        }
    );
    assert_eq!(replacing.result, PlaybackResult::Active);
}

#[test]
fn an_authored_play_refuses_a_speed_that_is_not_finite() {
    let mut scene = scene();
    let (node, id) = (scene.node, scene.blend_out);

    let (refused, held) = scene.harness.ctx(node, |ctx| {
        let montage = Assets::load(ctx, AssetRef::<Montage3D>::new(id)).expect("the catalog files the montage");
        let animator = Animator3D::of(ctx, node).expect("the node has an animator");
        let refused = animator.play_montage_authored(&montage, f32::NAN, PlaybackOwner::NONE);
        (refused, slot_held(ctx, node))
    });

    assert_eq!(refused, Err(AnimationPlayError::InvalidSpeed));
    assert!(!held);
}

#[test]
fn a_jump_moves_the_playback_to_the_named_section() {
    let mut scene = scene();
    let (node, id) = (scene.node, scene.blend_out);

    let (jumped, section) = scene.harness.ctx(node, |ctx| {
        let playback = play(ctx, node, id, SlotReplacement::Cut).expect("the montage is loaded");
        let jumped = Animator3D::jump_to_montage_section(ctx, node, playback, "Outro");
        let section = ctx.get_on::<Animator3D>(node).and_then(|animator| {
            animator
                .montage_instances()
                .get(SLOT)
                .map(|instance| instance.current_section)
        });
        (jumped, section)
    });

    assert_eq!(jumped, Ok(()));
    assert_eq!(section, Some(1));
}

#[test]
fn a_jump_names_what_stops_it() {
    let mut scene = scene();
    let (node, id) = (scene.node, scene.blend_out);
    let bare = scene.harness.spawn();

    let refused = scene.harness.ctx(node, |ctx| {
        let playback = play(ctx, node, id, SlotReplacement::Cut).expect("the montage is loaded");
        let unknown = Animator3D::jump_to_montage_section(ctx, node, playback, "Missing");
        let elsewhere = Animator3D::jump_to_montage_section(ctx, bare, playback, "Outro");
        Animator3D::of(ctx, node)
            .expect("the node has an animator")
            .stop_playback(playback, PlaybackStop::Immediate);
        let stopped = Animator3D::jump_to_montage_section(ctx, node, playback, "Outro");
        [unknown, elsewhere, stopped]
    });

    assert_eq!(
        refused,
        [
            Err(MontageSectionError::UnknownSection),
            Err(MontageSectionError::NotActive),
            Err(MontageSectionError::NotActive),
        ]
    );
}
