//! Declared-access Rust `ScriptCtx` and `CallAccess` tests for 2D skeletal
//! animation script types (`Animator2D`, `RuntimeSkin2D`, `SkeletonRenderer`,
//! `SkeletonShadowCaster`, `SocketAttachment2D`, `TransformAnimationTarget2D`,
//! `SkeletonCollider`, `RagdollMapping2D`).

use acacia_animation_core::{AnimationCheckpoints, AnimationFade, BoneIndex};
#[cfg(feature = "physics-2d")]
use acacia_animation_core::{AnimationUpdateMode, RagdollPhase, RagdollTransitionError};
use acacia_app::SortLayer;
use acacia_app::SortOrder;
use acacia_core::playback::{PlaybackHandle, PlaybackOwner, PlaybackResult, PlaybackStop};
use acacia_core::{Asset, AssetId, AssetRef, Color, NodePose2D};
use acacia_ecs::{Transform2D, WorldTransform2D};
use acacia_loader::catalog::TOML_CATALOG_SCHEMA;
use acacia_loader::{AssetServer, Handle, TomlCatalog};
use acacia_script_host::test_harness::ScriptHarness;
use acacia_script_rs::script::{Assets, ScriptCtx, Update, script};
use glam::Vec2;

use super::{make_skeleton, stored_test_skeleton};
use crate::script::{
    AnimationClip2D, Animator2D, Animator2DError, BonePose2D, IKConstraintIndex, PathConstraintIndex,
    PhysicsConstraintIndex, RagdollBoneEntry2D, RagdollMapping2D, RagdollMode2D, RuntimeSkin2D, RuntimeSkin2DError,
    Skeleton2D, SkeletonCollider, SkeletonRenderer, SkeletonRendererError, SkeletonShadowCaster, Skin2D, SlotIndex,
    SlotTintOverride2D, SocketAttachment2D, TrackMixBlend, TrackPlayOptions, TransformAnimationTarget2D,
    TransformConstraintIndex,
};
use crate::skeleton::{
    Attachment2D, BoundingBoxAttachment2D, PointAttachment2D, RuntimeSkinTable2D, SKELETON2D_FORMAT_VERSION,
    Skeleton2DLoader, SkeletonPose2D, Skin2DLoader, StoredSkin2D, StoredSkinEntry2D, VertexVertices2D,
    encode_skeleton_2d, encode_skin_2d,
};
use crate::tracks::{
    ANIMATION_CLIP_2D_FORMAT_VERSION, AnimationClip2DLoader, Curve2D, Keyframe2D, StoredAnimationClip2D, Timeline2D,
    encode_animation_clip_2d,
};

fn build_rich_skeleton_and_assets() -> [(AssetId, Vec<u8>); 4] {
    let skel_id = AssetId::new();
    let skin_id = AssetId::new();
    let clip_a_id = AssetId::new();
    let clip_b_id = AssetId::new();

    let mut stored_skel = stored_test_skeleton(true);
    stored_skel.default_skin.entries = vec![
        StoredSkinEntry2D {
            slot: 0,
            name: "muzzle".into(),
            attachment: Attachment2D::Point(PointAttachment2D {
                position: Vec2::new(4.0, 2.0),
                rotation: 0.25,
            }),
        },
        StoredSkinEntry2D {
            slot: 0,
            name: "hitbox".into(),
            attachment: Attachment2D::BoundingBox(BoundingBoxAttachment2D {
                vertices: VertexVertices2D::Local(vec![
                    Vec2::new(-5.0, -5.0),
                    Vec2::new(5.0, -5.0),
                    Vec2::new(5.0, 5.0),
                    Vec2::new(-5.0, 5.0),
                ]),
            }),
        },
    ];
    stored_skel.slots[0].attachment = Some("hitbox".into());
    stored_skel.named_skins.push(("armor".into(), skin_id));
    stored_skel.named_clips.push(("idle".into(), clip_a_id));

    let stored_skin = StoredSkin2D {
        version: SKELETON2D_FORMAT_VERSION,
        name: "armor".into(),
        skeleton: skel_id,
        bones: Vec::new(),
        ik_constraints: Vec::new(),
        transform_constraints: Vec::new(),
        path_constraints: Vec::new(),
        physics_constraints: Vec::new(),
        entries: vec![StoredSkinEntry2D {
            slot: 0,
            name: "muzzle".into(),
            attachment: Attachment2D::Point(PointAttachment2D {
                position: Vec2::new(12.0, 6.0),
                rotation: 0.5,
            }),
        }],
    };

    let curve_a = Curve2D::new(vec![Keyframe2D::linear(0.0, [0.0]), Keyframe2D::linear(0.5, [20.0])]).expect("curve a");
    let clip_a = StoredAnimationClip2D {
        version: ANIMATION_CLIP_2D_FORMAT_VERSION,
        name: "idle".into(),
        skeleton: skel_id,
        duration: 0.5,
        timelines: vec![Timeline2D::BoneTranslateX {
            bone: 0,
            curve: curve_a,
        }],
        tags: Vec::new(),
        sync_markers: Vec::new(),
    };

    let curve_b = Curve2D::new(vec![Keyframe2D::linear(0.0, [0.0]), Keyframe2D::linear(1.0, [40.0])]).expect("curve b");
    let clip_b = StoredAnimationClip2D {
        version: ANIMATION_CLIP_2D_FORMAT_VERSION,
        name: "walk".into(),
        skeleton: skel_id,
        duration: 1.0,
        timelines: vec![Timeline2D::BoneTranslateX {
            bone: 0,
            curve: curve_b,
        }],
        tags: Vec::new(),
        sync_markers: Vec::new(),
    };

    [
        (skel_id, encode_skeleton_2d(&stored_skel).expect("encode skel")),
        (skin_id, encode_skin_2d(&stored_skin).expect("encode skin")),
        (clip_a_id, encode_animation_clip_2d(&clip_a).expect("encode clip a")),
        (clip_b_id, encode_animation_clip_2d(&clip_b).expect("encode clip b")),
    ]
}

fn serve_skeletal_assets(harness: &mut ScriptHarness) -> (AssetId, AssetId, AssetId, AssetId) {
    let [
        (skel_id, skel_bytes),
        (skin_id, skin_bytes),
        (clip_a_id, clip_a_bytes),
        (clip_b_id, clip_b_bytes),
    ] = build_rich_skeleton_and_assets();
    let catalog = format!(
        "schema = {TOML_CATALOG_SCHEMA}\n\
         [[groups]]\nid = 1\nfile = \"group.bin\"\ncompression = \"none\"\n\
         [[entries]]\nasset_id = \"{skel_id}\"\ntype_name = \"{}\"\n\
         content_group = 1\noffset = 0\ncompressed_size = 0\nuncompressed_size = 0\n\
         keys = [\"project://hero.acaciadata\"]\n\
         [[entries]]\nasset_id = \"{skin_id}\"\ntype_name = \"{}\"\n\
         content_group = 1\noffset = 1\ncompressed_size = 0\nuncompressed_size = 0\n\
         keys = [\"project://armor.acaciadata\"]\n\
         [[entries]]\nasset_id = \"{clip_a_id}\"\ntype_name = \"{}\"\n\
         content_group = 1\noffset = 2\ncompressed_size = 0\nuncompressed_size = 0\n\
         keys = [\"project://idle.acaciadata\"]\n\
         [[entries]]\nasset_id = \"{clip_b_id}\"\ntype_name = \"{}\"\n\
         content_group = 1\noffset = 3\ncompressed_size = 0\nuncompressed_size = 0\n\
         keys = [\"project://walk.acaciadata\"]\n",
        Skeleton2D::TYPE_NAME,
        Skin2D::TYPE_NAME,
        AnimationClip2D::TYPE_NAME,
        AnimationClip2D::TYPE_NAME,
    );
    let mut server = AssetServer::new();
    server.register_loader(Skeleton2DLoader);
    server.register_loader(Skin2DLoader);
    server.register_loader(AnimationClip2DLoader);
    server.add_catalog(TomlCatalog::from_toml(&catalog).expect("valid catalog"));
    let h_skel = server.load_from_bytes::<Skeleton2D>(skel_id, &skel_bytes);
    let h_skin = server.load_from_bytes::<Skin2D>(skin_id, &skin_bytes);
    let h_a = server.load_from_bytes::<AnimationClip2D>(clip_a_id, &clip_a_bytes);
    let h_b = server.load_from_bytes::<AnimationClip2D>(clip_b_id, &clip_b_bytes);
    server.process_dependencies();
    assert!(h_skel.get().is_some());
    assert!(h_skin.get().is_some());
    assert!(h_a.get().is_some());
    assert!(h_b.get().is_some());

    harness.insert_resource(server);
    harness.insert_resource(RuntimeSkinTable2D::new());
    harness.insert_resource(AnimationCheckpoints::default());
    (skel_id, skin_id, clip_a_id, clip_b_id)
}

#[test]
fn script_ctx_animator2d_tracks_chaining_skins_overrides_and_queries() {
    let mut harness = ScriptHarness::new();
    let (skel_id, skin_id, clip_a_id, clip_b_id) = serve_skeletal_assets(&mut harness);
    let node = harness.spawn();
    harness.add_component(node, Animator2D::new(Handle::new(AssetId::NIL)));
    harness.add_component(node, Transform2D::default().with_local_position(Vec2::new(100.0, 50.0)));

    let (first, chained, empty_chained, counts, hit, point_pose) = harness.ctx(node, |ctx| {
        assert_eq!(
            Animator2D::set_skeleton(ctx, node, AssetRef::nil()),
            Err(Animator2DError::EmptyAsset)
        );
        Animator2D::set_skeleton(ctx, node, AssetRef::new(skel_id)).expect("bind skeleton");
        Animator2D::set_skin(ctx, node, Some(AssetRef::new(skin_id))).expect("bind skin");
        Animator2D::set_clip(ctx, node, Some(AssetRef::new(clip_a_id))).expect("bind default clip");

        let counts = (
            Animator2D::bone_count(ctx, node),
            Animator2D::slot_count(ctx, node),
            Animator2D::get_bone_index(ctx, node, "tip"),
            Animator2D::get_slot_index(ctx, node, "body"),
        );

        // Evaluate initial pose so bounding box and point queries have world matrices.
        {
            let skel_h = Assets::load(ctx, AssetRef::<Skeleton2D>::new(skel_id)).expect("skel");
            skel_h
                .asset(|skel| {
                    let anim = Animator2D::of(ctx, node).expect("animator");
                    *anim.pose_mut() = SkeletonPose2D::new(skel);
                })
                .expect("reset pose");
        }

        let mut custom = RuntimeSkin2D::new(ctx, AssetRef::new(skel_id)).expect("runtime skin");
        assert_eq!(
            RuntimeSkin2D::new(ctx, AssetRef::nil()).unwrap_err(),
            RuntimeSkin2DError::EmptyAsset
        );
        custom.add_skin(ctx, AssetRef::new(skin_id)).expect("add skin");
        custom
            .copy_slot_entry(ctx, SlotIndex { value: 0 }, "muzzle", AssetRef::new(skin_id))
            .expect("copy slot entry");
        Animator2D::set_runtime_skin(ctx, node, Some(&custom)).expect("bind runtime skin");

        let hit = Animator2D::hit_test_bounding_box(ctx, node, Vec2::new(100.0, 50.0));

        Animator2D::of(ctx, node)
            .expect("animator")
            .set_slot_attachment(SlotIndex { value: 0 }, Some("muzzle"))
            .expect("override slot to muzzle");
        let point_pose = Animator2D::sample_point_attachment(ctx, node, SlotIndex { value: 0 });

        assert!(
            custom
                .remove_slot_entry(SlotIndex { value: 0 }, "muzzle")
                .expect("remove slot entry")
        );
        custom.clear().expect("clear runtime skin");

        let owner = acacia_core::engine::playback_owner_from_raw(11);
        let first = Animator2D::play_track(
            ctx,
            node,
            0,
            AssetRef::new(clip_a_id),
            false,
            TrackMixBlend::Replace,
            1.5,
            AnimationFade::default(),
            owner,
        )
        .expect("play track 0");

        let chained = Animator2D::then_track(
            ctx,
            node,
            first,
            AssetRef::new(clip_b_id),
            TrackPlayOptions {
                looped: true,
                speed: 2.0,
                alpha: 0.8,
                owner,
                ..TrackPlayOptions::default()
            },
            0.0,
        )
        .expect("then_track");

        let empty_chained = Animator2D::of(ctx, node)
            .expect("animator")
            .then_empty_track(
                first,
                AnimationFade {
                    seconds: 0.1,
                    ..AnimationFade::default()
                },
                0.25,
            )
            .expect("then_empty_track");

        {
            let anim = Animator2D::of(ctx, node).expect("animator");
            anim.set_mix(
                AssetRef::new(clip_a_id),
                AssetRef::new(clip_b_id),
                AnimationFade {
                    seconds: 0.2,
                    ..AnimationFade::default()
                },
            )
            .expect("set_mix");
            anim.set_track_alpha(0, 0.5).expect("set_track_alpha");
            anim.set_track_speed(0, 1.25).expect("set_track_speed");
            anim.seek_track(0, 0.1).expect("seek_track");
            assert_eq!(anim.get_track_playback(0), first);
            assert_eq!(anim.get_track_alpha(0), Some(0.5));
            assert_eq!(anim.get_track_speed(0), Some(1.25));
            assert_eq!(anim.get_track_time(0), Some(0.1));

            let override_pose = BonePose2D::new(
                NodePose2D::new(Vec2::new(3.0, 4.0), 0.5, Vec2::ONE),
                Vec2::new(0.1, 0.0),
            );
            anim.set_bone_local_override(BoneIndex { value: 1 }, override_pose, 1.0)
                .expect("bone override");
            anim.set_ik_mix(IKConstraintIndex { value: 0 }, 0.75, 0.1, -1)
                .expect("ik mix");
            anim.set_transform_constraint_mix(
                TransformConstraintIndex { value: 0 },
                0.5,
                Vec2::splat(0.5),
                Vec2::ONE,
                0.25,
            )
            .expect("transform mix");
            anim.set_path_constraint_position(PathConstraintIndex { value: 0 }, 0.25, 1.0)
                .expect("path pos");
            anim.set_path_constraint_mix(PathConstraintIndex { value: 0 }, 0.5, Vec2::ONE)
                .expect("path mix");
            anim.set_physics_constraint_mix(PhysicsConstraintIndex { value: 0 }, 0.9)
                .expect("physics mix");
            anim.physics_translate(Vec2::new(2.0, -1.0)).expect("physics translate");
            anim.physics_rotate(Vec2::ZERO, 0.2).expect("physics rotate");
            anim.reset_physics();
        }

        let cp = Animator2D::capture_checkpoint(ctx, node).expect("checkpoint requested");
        assert_eq!(cp.is_ready(), Ok(false));

        (first, chained, empty_chained, counts, hit, point_pose)
    });

    assert!(first.is_valid());
    assert!(chained.is_valid());
    assert!(empty_chained.is_valid());
    assert_eq!(
        counts,
        (
            Some(2),
            Some(1),
            Some(BoneIndex { value: 1 }),
            Some(SlotIndex { value: 0 }),
        )
    );
    assert_eq!(hit, Some(SlotIndex { value: 0 }));
    let point_pose = point_pose.expect("sampled point attachment");
    assert!((point_pose.position.x - 112.0).abs() < 1e-4);
    assert!((point_pose.position.y - 56.0).abs() < 1e-4);

    // Dropping `RuntimeSkin2D` at the end of `harness.ctx` must release its entry in `RuntimeSkinTable2D`.
    let remaining = harness.ctx(node, |ctx| {
        let anim = ctx.get_on::<Animator2D>(node).expect("animator");
        ctx.resource::<RuntimeSkinTable2D>()
            .and_then(|t| t.get(anim.runtime_skin()))
            .is_some()
    });
    assert!(!remaining, "RuntimeSkin2D Drop must release its host table entry");
}

#[test]
fn clearing_the_runtime_skin_keeps_the_authored_skin() {
    let mut harness = ScriptHarness::new();
    let (skel_id, skin_id, ..) = serve_skeletal_assets(&mut harness);
    let node = harness.spawn();
    harness.add_component(node, Animator2D::new(Handle::new(AssetId::NIL)));
    harness.ctx(node, |ctx| {
        Animator2D::set_skin(ctx, node, Some(AssetRef::new(skin_id))).expect("bind skin");
        let skin = RuntimeSkin2D::new(ctx, AssetRef::new(skel_id)).expect("runtime skin");
        Animator2D::set_runtime_skin(ctx, node, Some(&skin)).expect("bind runtime skin");
        assert!(Animator2D::of(ctx, node).expect("animator").runtime_skin().is_valid());

        Animator2D::set_runtime_skin(ctx, node, None).expect("clear runtime skin");
        let animator = Animator2D::of(ctx, node).expect("animator");
        assert!(!animator.runtime_skin().is_valid());
        assert_eq!(animator.skin().id(), skin_id);
    });
}

#[test]
fn a_runtime_skin_of_another_world_is_refused_and_the_bound_one_stays() {
    let mut other = ScriptHarness::new();
    let (other_skel, ..) = serve_skeletal_assets(&mut other);
    let other_node = other.spawn();
    let foreign = other.ctx(other_node, |ctx| {
        RuntimeSkin2D::new(ctx, AssetRef::new(other_skel)).expect("foreign skin")
    });

    let mut harness = ScriptHarness::new();
    let (skel_id, ..) = serve_skeletal_assets(&mut harness);
    let node = harness.spawn();
    let bare = harness.spawn();
    harness.add_component(node, Animator2D::new(Handle::new(AssetId::NIL)));
    let own = harness.ctx(node, |ctx| {
        // Two skins, so the bound handle is not the one the foreign skin has.
        let _first = RuntimeSkin2D::new(ctx, AssetRef::new(skel_id)).expect("first skin");
        let own = RuntimeSkin2D::new(ctx, AssetRef::new(skel_id)).expect("own skin");
        Animator2D::set_runtime_skin(ctx, node, Some(&own)).expect("bind own skin");
        let bound = Animator2D::of(ctx, node).expect("animator").runtime_skin();

        assert_eq!(
            Animator2D::set_runtime_skin(ctx, node, Some(&foreign)),
            Err(Animator2DError::InvalidRuntimeSkin)
        );
        assert_eq!(Animator2D::of(ctx, node).expect("animator").runtime_skin(), bound);
        assert_eq!(
            Animator2D::set_runtime_skin(ctx, bare, Some(&own)),
            Err(Animator2DError::MissingAnimator)
        );
        own
    });

    drop(other);
    harness.ctx(node, |ctx| {
        let bound = Animator2D::of(ctx, node).expect("animator").runtime_skin();
        assert_eq!(
            Animator2D::set_runtime_skin(ctx, node, Some(&foreign)),
            Err(Animator2DError::InvalidRuntimeSkin)
        );
        assert_eq!(Animator2D::of(ctx, node).expect("animator").runtime_skin(), bound);
    });
    drop(own);
}

#[test]
fn script_ctx_companion_2d_components_round_trip() {
    let mut harness = ScriptHarness::new();
    let (_, skel_handle) = make_skeleton(false);
    let node = harness.spawn();
    let body = harness.spawn();

    harness.add_component(node, Animator2D::new(skel_handle));
    harness.add_component(node, SkeletonRenderer::default());
    harness.add_component(node, SkeletonShadowCaster::default());
    harness.add_component(node, SocketAttachment2D::default());
    harness.add_component(node, TransformAnimationTarget2D::default());
    harness.add_component(node, SkeletonCollider::default());
    harness.add_component(node, RagdollMapping2D::default());

    harness.ctx(node, |ctx| {
        let renderer = SkeletonRenderer::of(ctx, node).expect("renderer");
        assert_eq!(
            renderer.set_color(Color::new(2.0, 0.0, 0.0, 1.0)),
            Err(SkeletonRendererError::ColorOutOfRange)
        );
        renderer.set_color(Color::new(0.5, 0.6, 0.7, 1.0)).unwrap();
        renderer.set_dark_color(Some(Color::new(0.1, 0.2, 0.3, 1.0))).unwrap();
        renderer.set_fill(Color::new(1.0, 1.0, 1.0, 0.25)).unwrap();
        renderer.set_sort_layer(SortLayer::new(3));
        renderer.set_sort_order(SortOrder::new(-7));
        renderer.set_visible(false);
        renderer.set_premultiplied_alpha(false);
        renderer
            .set_slot_tint_override(0, SlotTintOverride2D::new(Color::WHITE, Some(Color::BLACK)).unwrap())
            .unwrap();
        renderer.set_separator_slots(vec![2, 0, 2]).unwrap();
        assert_eq!(renderer.separator_slots(), &[0, 2]);
        assert!(renderer.clear_slot_tint_override(0));

        let shadow = SkeletonShadowCaster::of(ctx, node).expect("shadow");
        shadow.set_source_slot(Some("hull"));
        assert_eq!(shadow.source_slot(), Some("hull"));

        let socket = SocketAttachment2D::of(ctx, node).expect("socket");
        socket.set_source(Some(node));
        socket.set_bone_name("tip");
        socket.set_offset_position(Vec2::new(5.0, -3.0));
        socket.set_offset_rotation(0.5);
        socket.set_offset_scale(Vec2::splat(2.0));
        assert_eq!(socket.bone_name(), "tip");

        let target = TransformAnimationTarget2D::of(ctx, node).expect("target");
        target.set_bone_index(1);
        target.set_import_scale(0.5);
        assert_eq!(target.bone_index(), 1);
        assert_eq!(target.import_scale(), 0.5);

        let collider = SkeletonCollider::of(ctx, node).expect("collider");
        collider.set_source(Some(node));
        collider.set_slot_name("body");
        collider.set_attachment_override("hitbox");
        collider.set_is_trigger(true);
        assert!(collider.is_trigger());

        let ragdoll = RagdollMapping2D::of(ctx, node).expect("ragdoll");
        ragdoll.set_mode(RagdollMode2D::Ragdoll);
        ragdoll.set_blend_duration(0.3);
        ragdoll.set_recovery_root_bone("root");
        ragdoll.set_bones(vec![RagdollBoneEntry2D {
            bone_name: "root".into(),
            body_entity: Some(body),
            physics_weight: 0.75,
        }]);
        assert_eq!(ragdoll.bones().len(), 1);

        #[cfg(feature = "physics-2d")]
        {
            assert_eq!(
                Animator2D::enter_ragdoll(ctx, node, 0.2),
                Err(RagdollTransitionError::UpdateMode)
            );
            Animator2D::of(ctx, node)
                .unwrap()
                .set_update_mode(AnimationUpdateMode::Fixed);
            Animator2D::enter_ragdoll(ctx, node, 0.25).expect("enter ragdoll");
            assert_eq!(
                Animator2D::get_ragdoll_state(ctx, node).map(|s| s.phase),
                Some(RagdollPhase::Entering)
            );
            Animator2D::recover_from_ragdoll(ctx, node, 0.0).expect("recover ragdoll");
            assert_eq!(
                Animator2D::get_ragdoll_state(ctx, node).map(|s| s.phase),
                Some(RagdollPhase::Animated)
            );
        }
    });
}

#[script(access(call_write(Animator2D)))]
#[derive(Clone, Default)]
struct DeclaredTrackWriter {
    clip: AssetRef<AnimationClip2D>,
    handle: Option<PlaybackHandle>,
}

impl Update for DeclaredTrackWriter {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let node = cx.entity();
        let h = Animator2D::play_track(
            cx,
            node,
            0,
            self.clip,
            true,
            TrackMixBlend::Replace,
            1.0,
            AnimationFade::default(),
            PlaybackOwner::NONE,
        )
        .expect("declared call_write plays track");
        self.handle = Some(h);
    }
}

#[script(access(call_read(Animator2D)))]
#[derive(Clone, Default)]
struct ReadOnlyTrackWriter {
    clip: AssetRef<AnimationClip2D>,
}

impl Update for ReadOnlyTrackWriter {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let node = cx.entity();
        let _ = Animator2D::play_track(
            cx,
            node,
            0,
            self.clip,
            false,
            TrackMixBlend::Replace,
            1.0,
            AnimationFade::default(),
            PlaybackOwner::NONE,
        );
    }
}

#[script(access(read(Transform2D)))]
#[derive(Clone, Default)]
struct UndeclaredBoneReader;

impl Update for UndeclaredBoneReader {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let node = cx.entity();
        let _ = Animator2D::bone_count(cx, node);
    }
}

#[test]
fn declared_call_write_animator2d_plays_and_stops_track() {
    let mut harness = ScriptHarness::new();
    let (skel_id, _, clip_a_id, _) = serve_skeletal_assets(&mut harness);
    let node = harness.spawn();
    harness.add_component(node, Animator2D::new(Handle::new(AssetId::NIL)));
    harness.add_component(node, Transform2D::default());
    harness.add_component(node, WorldTransform2D::identity());
    #[cfg(feature = "physics-2d")]
    harness.add_component(node, RagdollMapping2D::default());
    harness.ctx(node, |ctx| {
        Animator2D::set_skeleton(ctx, node, AssetRef::new(skel_id)).unwrap();
    });

    harness.attach(node, DeclaredTrackWriter::default());
    harness.script::<DeclaredTrackWriter, _>(node, |s, _| s.clip = AssetRef::new(clip_a_id));
    harness.update();

    let handle = harness
        .script::<DeclaredTrackWriter, _>(node, |s, _| s.handle)
        .expect("track handle");
    let status = harness.ctx(node, |ctx| {
        let anim = Animator2D::of(ctx, node).unwrap();
        let before = anim.query_playback(handle).result;
        anim.stop_playback(handle, PlaybackStop::Immediate);
        let after = anim.query_playback(handle).result;
        (before, after)
    });
    assert_eq!(status, (PlaybackResult::Active, PlaybackResult::Cancelled));
}

#[test]
#[should_panic(expected = "`acacia_animation2d::ReadOnlyTrackWriter::update` faulted in Update on ")]
fn declared_call_read_animator2d_faults_on_track_write() {
    let mut harness = ScriptHarness::new();
    let (_, _, clip_a_id, _) = serve_skeletal_assets(&mut harness);
    let node = harness.spawn();
    harness.add_component(node, Animator2D::new(Handle::new(AssetId::NIL)));
    harness.add_component(node, Transform2D::default());
    harness.add_component(node, WorldTransform2D::identity());
    #[cfg(feature = "physics-2d")]
    harness.add_component(node, RagdollMapping2D::default());
    harness.attach(node, ReadOnlyTrackWriter::default());
    harness.script::<ReadOnlyTrackWriter, _>(node, |s, _| s.clip = AssetRef::new(clip_a_id));
    harness.update();
}

#[test]
#[should_panic(expected = "`acacia_animation2d::UndeclaredBoneReader::update` faulted in Update on ")]
fn undeclared_animator2d_read_faults() {
    let mut harness = ScriptHarness::new();
    let _ = serve_skeletal_assets(&mut harness);
    let node = harness.spawn();
    harness.add_component(node, Animator2D::new(Handle::new(AssetId::NIL)));
    harness.add_component(node, Transform2D::default());
    harness.add_component(node, WorldTransform2D::identity());
    #[cfg(feature = "physics-2d")]
    harness.add_component(node, RagdollMapping2D::default());
    harness.attach(node, UndeclaredBoneReader);
    harness.update();
}
