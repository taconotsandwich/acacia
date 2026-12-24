use acacia_core::playback::{PlaybackHandle, PlaybackResult};
use acacia_core::{Asset, AssetId, AssetRef};
use acacia_loader::catalog::TOML_CATALOG_SCHEMA;
use acacia_loader::{AssetServer, TomlCatalog};
use acacia_script_host::test_harness::ScriptHarness;

use super::{forward_animation, loaded_handle};
use crate::clip::{PlaybackDirection, StoredSpriteAnimationClip};
use crate::{Animator2D, SpriteAnimationClip, SpriteAnimationClipLoader, SpritePlayError, SpriteReplacement};

mod declared;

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

/// A server whose catalog files each id as a sprite animation clip and holds
/// the clip loaded under it, in the world of `harness`.
fn serve(harness: &mut ScriptHarness, clips: &[(AssetId, SpriteAnimationClip)]) {
    let mut catalog =
        format!("schema = {TOML_CATALOG_SCHEMA}\n[[groups]]\nid = 1\nfile = \"group.bin\"\ncompression = \"none\"\n");
    for (index, (id, _)) in clips.iter().enumerate() {
        catalog.push_str(&format!(
            "[[entries]]\nasset_id = \"{id}\"\ntype_name = \"{}\"\ncontent_group = 1\noffset = {index}\n\
             compressed_size = 0\nuncompressed_size = 0\nkeys = [\"project://clip-{index}.acaciadata\"]\n",
            SpriteAnimationClip::TYPE_NAME
        ));
    }
    let empty = StoredSpriteAnimationClip {
        frames: Vec::new(),
        frame_durations: Vec::new(),
        repeat_count: 0,
        direction: PlaybackDirection::Forward,
    };
    let bytes = acacia_binary::binary_value::encode(&acacia_binary::to_value(&empty).unwrap()).unwrap();
    let mut server = AssetServer::new();
    server.register_loader(SpriteAnimationClipLoader);
    server.add_catalog(TomlCatalog::from_toml(&catalog).unwrap());
    for (id, clip) in clips {
        let handle = server.load_from_bytes::<SpriteAnimationClip>(*id, &bytes);
        assert!(acacia_loader::engine::handle_reload_with(&handle, clip.clone()));
    }
    harness.insert_resource(server);
}

/// A node with an animator bound to a clip nobody serves.
fn animated(harness: &mut ScriptHarness) -> acacia_ecs::Entity {
    let node = harness.spawn();
    harness.add_component(node, Animator2D::new(loaded_handle(forward_animation(1, 1.0, 0))));
    node
}

/// What a script reads back of the animator on `node`: its clip id, whether it
/// plays, the playback it shows and its speed.
fn bound(harness: &mut ScriptHarness, node: acacia_ecs::Entity) -> (AssetId, bool, PlaybackHandle, f32) {
    harness.ctx(node, |ctx| {
        let animator = ctx.get_on::<Animator2D>(node).expect("the node has an animator");
        (
            animator.animation().id(),
            animator.is_playing(),
            animator.current_playback(),
            animator.speed(),
        )
    })
}

#[test]
fn play_binds_the_host_clip_and_the_frame_reads_back_through_the_host() {
    let mut harness = ScriptHarness::new();
    let id = AssetId::new();
    serve(&mut harness, &[(id, forward_animation(4, 0.25, 0))]);
    let node = animated(&mut harness);

    let read = harness.ctx(node, |ctx| {
        Animator2D::play(ctx, node, AssetRef::new(id)).unwrap();
        Animator2D::of(ctx, node).unwrap().seek(0.5);
        (Animator2D::current_frame(ctx, node), Animator2D::progress(ctx, node))
    });

    assert_eq!(read, (Some(2), Some(0.5)));
    assert_eq!(bound(&mut harness, node), (id, true, PlaybackHandle::INVALID, 1.0));
}

#[test]
fn reads_need_an_animator_and_a_clip_the_host_serves() {
    let mut harness = ScriptHarness::new();
    serve(&mut harness, &[]);
    let node = animated(&mut harness);
    let bare = harness.spawn();

    let read = harness.ctx(node, |ctx| {
        [node, bare].map(|entity| {
            (
                Animator2D::current_frame(ctx, entity),
                Animator2D::progress(ctx, entity),
            )
        })
    });

    assert_eq!(read, [(None, None), (None, None)]);
}

#[test]
fn play_refuses_what_it_cannot_bind_and_leaves_the_animator_alone() {
    let mut harness = ScriptHarness::new();
    let id = AssetId::new();
    serve(&mut harness, &[(id, forward_animation(4, 0.25, 0))]);
    let node = animated(&mut harness);
    let bare = harness.spawn();
    let before = bound(&mut harness, node);

    let errors = harness.ctx(node, |ctx| {
        [
            Animator2D::play(ctx, bare, AssetRef::new(id)),
            Animator2D::play(ctx, node, AssetRef::nil()),
            Animator2D::play(ctx, node, AssetRef::new(AssetId::new())),
        ]
    });

    assert_eq!(
        errors,
        [
            Err(SpritePlayError::MissingAnimator),
            Err(SpritePlayError::EmptyClip),
            Err(SpritePlayError::UnresolvedClip),
        ]
    );
    assert_eq!(bound(&mut harness, node), before);
    assert!(!before.1);
    assert_eq!(
        SpritePlayError::Speed.to_string(),
        "sprite animation speed must be finite"
    );
}

#[test]
fn play_owned_returns_the_handle_its_result_is_read_by() {
    let mut harness = ScriptHarness::new();
    let id = AssetId::new();
    serve(&mut harness, &[(id, forward_animation(4, 0.25, 0))]);
    let node = animated(&mut harness);
    let owner = acacia_core::engine::playback_owner_from_raw(7);

    let (playing, rejected, speed, results) = harness.ctx(node, |ctx| {
        let clip = AssetRef::new(id);
        let playing = Animator2D::play_owned(ctx, node, clip, SpriteReplacement::Interrupt, 2.0, owner).unwrap();
        let rejected = Animator2D::play_owned(ctx, node, clip, SpriteReplacement::Reject, 1.0, owner).unwrap();
        let speed = Animator2D::play_owned(ctx, node, clip, SpriteReplacement::Interrupt, f32::NAN, owner);
        let animator = ctx.get_on::<Animator2D>(node).unwrap();
        let results = [playing, rejected].map(|handle| animator.query_playback(handle).result);
        (playing, rejected, speed, results)
    });

    assert_ne!(playing, rejected);
    assert_eq!(speed, Err(SpritePlayError::Speed));
    assert_eq!(results, [PlaybackResult::Active, PlaybackResult::Rejected]);
    assert_eq!(bound(&mut harness, node), (id, true, playing, 2.0));
}
