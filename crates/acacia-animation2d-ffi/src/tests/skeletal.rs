//! C ABI tests for `Animator2D`, `RuntimeSkin2D`, `Skeleton2D` and
//! `AnimationClip2D` asset queries, `SkeletonRenderer`, `SkeletonShadowCaster`,
//! `SocketAttachment2D`, `TransformAnimationTarget2D`, `SkeletonCollider`,
//! `RagdollMapping2D`, and managed component probes `90..=96`.

use acacia_animation_core::AnimationCheckpoints;
use acacia_animation2d::skeleton::{
    Attachment2D, BoneData2D, BoneInheritMode, BonePose2D, IKConstraintData2D, PointAttachment2D, RuntimeSkinTable2D,
    SKELETON2D_FORMAT_VERSION, Skeleton2D, Skeleton2DLoader, Skin2D, Skin2DLoader, SlotBlendMode, SlotData2D,
    StoredSkeleton2D, StoredSkin2D, StoredSkinEntry2D, encode_skeleton_2d, encode_skin_2d,
};
use acacia_animation2d::tracks::{
    ANIMATION_CLIP_2D_FORMAT_VERSION, AnimationClip2D, AnimationClip2DLoader, Curve2D, Keyframe2D,
    StoredAnimationClip2D, Timeline2D, encode_animation_clip_2d,
};
use acacia_animation2d::{
    Animator2D, RagdollMapping2D, SkeletonCollider, SkeletonRenderer, SkeletonShadowCaster, SocketAttachment2D,
    SpriteAnimator, TransformAnimationTarget2D,
};
use acacia_core::playback::{PlaybackContribution, PlaybackResult};
use acacia_core::{Asset, AssetId, Color, NodePose2D, Vector2};
use acacia_ecs::World;
use acacia_ffi_abi::{In, Out};
use acacia_loader::catalog::TOML_CATALOG_SCHEMA;
use acacia_loader::{AssetServer, Handle, TomlCatalog};
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{
    begin_script_overlay, clear_commands, end_script_overlay, enter_deferred, exit_deferred, flush_core_commands,
};
use acacia_scripting_core::types::{FfiColor, FfiTextureRef};
use acacia_scripting_core::{FfiEntity, FfiPlaybackHandle, FfiPlaybackStatus, FfiVec2, StatusCode};
use acacia_scripting_ffi::domain_commands::{clear_domain_commands, flush_domain_commands};
use acacia_scripting_ffi::ffi::component_probe::acacia_component_exists;
use acacia_scripting_ffi::ffi::curve::FfiEase;

use super::super::*;

fn linear_ease() -> FfiEase {
    FfiEase {
        tag: 0,
        a: 0,
        b: 0,
        c: 0,
        d: 0,
    }
}

fn setup_skeletal_world() -> (World, AssetId, AssetId, AssetId) {
    let mut world = World::new();
    world.register_component::<SpriteAnimator>("SpriteAnimator");
    world.register_component::<Animator2D>("Animator2D");
    world.register_component::<SkeletonRenderer>("SkeletonRenderer");
    world.register_component::<SkeletonShadowCaster>("SkeletonShadowCaster");
    world.register_component::<SocketAttachment2D>("SocketAttachment2D");
    world.register_component::<TransformAnimationTarget2D>("TransformAnimationTarget2D");
    world.register_component::<SkeletonCollider>("SkeletonCollider");
    world.register_component::<RagdollMapping2D>("RagdollMapping2D");

    let skel_id = AssetId::new();
    let skin_id = AssetId::new();
    let clip_id = AssetId::new();

    let stored_skel = StoredSkeleton2D {
        version: SKELETON2D_FORMAT_VERSION,
        name: "hero".into(),
        bones: vec![
            BoneData2D {
                name: "root".into(),
                parent: None,
                length: 0.0,
                setup: BonePose2D::IDENTITY,
                inherit: BoneInheritMode::Normal,
                skin_required: false,
            },
            BoneData2D {
                name: "arm".into(),
                parent: Some(0),
                length: 10.0,
                setup: BonePose2D::new(
                    NodePose2D::new(Vector2::new(5.0, 0.0), 0.0, Vector2::ONE),
                    Vector2::ZERO,
                ),
                inherit: BoneInheritMode::Normal,
                skin_required: false,
            },
        ],
        slots: vec![SlotData2D {
            name: "weapon".into(),
            bone: 1,
            color: Color::WHITE,
            dark_color: None,
            attachment: None,
            blend_mode: SlotBlendMode::Normal,
        }],
        default_skin: StoredSkin2D {
            version: SKELETON2D_FORMAT_VERSION,
            name: "default".into(),
            skeleton: AssetId::NIL,
            bones: Vec::new(),
            ik_constraints: Vec::new(),
            transform_constraints: Vec::new(),
            path_constraints: Vec::new(),
            physics_constraints: Vec::new(),
            entries: Vec::new(),
        },
        ik_constraints: vec![IKConstraintData2D {
            name: "arm_ik".into(),
            order: 0,
            skin_required: false,
            bones: vec![1],
            target: 0,
            mix: 1.0,
            softness: 0.0,
            bend_direction: 1,
            compress: false,
            stretch: false,
            uniform: false,
        }],
        transform_constraints: Vec::new(),
        path_constraints: Vec::new(),
        physics_constraints: Vec::new(),
        named_skins: vec![("gold".into(), skin_id)],
        named_clips: vec![("slash".into(), clip_id)],
    };

    let stored_skin = StoredSkin2D {
        version: SKELETON2D_FORMAT_VERSION,
        name: "gold".into(),
        skeleton: skel_id,
        bones: Vec::new(),
        ik_constraints: Vec::new(),
        transform_constraints: Vec::new(),
        path_constraints: Vec::new(),
        physics_constraints: Vec::new(),
        entries: vec![StoredSkinEntry2D {
            slot: 0,
            name: "tip".into(),
            attachment: Attachment2D::Point(PointAttachment2D {
                position: Vector2::new(7.0, 3.0),
                rotation: 0.0,
            }),
        }],
    };

    let curve = Curve2D::new(vec![Keyframe2D::linear(0.0, [0.0]), Keyframe2D::linear(0.75, [15.0])]).expect("curve");
    let stored_clip = StoredAnimationClip2D {
        version: ANIMATION_CLIP_2D_FORMAT_VERSION,
        name: "slash".into(),
        skeleton: skel_id,
        duration: 0.75,
        timelines: vec![Timeline2D::BoneTranslateX { bone: 0, curve }],
        tags: Vec::new(),
        sync_markers: Vec::new(),
    };

    let catalog = format!(
        "schema = {TOML_CATALOG_SCHEMA}\n\
         [[groups]]\nid = 1\nfile = \"group.bin\"\ncompression = \"none\"\n\
         [[entries]]\nasset_id = \"{skel_id}\"\ntype_name = \"{}\"\n\
         content_group = 1\noffset = 0\ncompressed_size = 0\nuncompressed_size = 0\n\
         keys = [\"project://hero.acaciadata\"]\n\
         [[entries]]\nasset_id = \"{skin_id}\"\ntype_name = \"{}\"\n\
         content_group = 1\noffset = 1\ncompressed_size = 0\nuncompressed_size = 0\n\
         keys = [\"project://gold.acaciadata\"]\n\
         [[entries]]\nasset_id = \"{clip_id}\"\ntype_name = \"{}\"\n\
         content_group = 1\noffset = 2\ncompressed_size = 0\nuncompressed_size = 0\n\
         keys = [\"project://slash.acaciadata\"]\n",
        Skeleton2D::TYPE_NAME,
        Skin2D::TYPE_NAME,
        AnimationClip2D::TYPE_NAME,
    );
    let mut server = AssetServer::new();
    server.register_loader(Skeleton2DLoader);
    server.register_loader(Skin2DLoader);
    server.register_loader(AnimationClip2DLoader);
    server.add_catalog(TomlCatalog::from_toml(&catalog).unwrap());
    let _ = server.load_from_bytes::<Skeleton2D>(skel_id, &encode_skeleton_2d(&stored_skel).unwrap());
    let _ = server.load_from_bytes::<Skin2D>(skin_id, &encode_skin_2d(&stored_skin).unwrap());
    let _ = server.load_from_bytes::<AnimationClip2D>(clip_id, &encode_animation_clip_2d(&stored_clip).unwrap());
    server.process_dependencies();

    world.insert_resource(server);
    world.insert_resource(RuntimeSkinTable2D::new());
    world.insert_resource(AnimationCheckpoints::default());
    (world, skel_id, skin_id, clip_id)
}

#[test]
fn component_probe_covers_all_eight_2d_animation_component_kinds() {
    crate::register();
    let (mut world, _, _, _) = setup_skeletal_world();
    let empty = world.spawn();
    let full = world.spawn();
    world.add_component(
        full,
        acacia_animation2d::engine::animator_new(Handle::new(AssetId::new())),
    );
    world.add_component(full, Animator2D::default());
    world.add_component(full, SkeletonRenderer::default());
    world.add_component(full, SkeletonShadowCaster::default());
    world.add_component(full, SocketAttachment2D::default());
    world.add_component(full, TransformAnimationTarget2D::default());
    world.add_component(full, SkeletonCollider::default());
    world.add_component(full, RagdollMapping2D::default());

    enter_world(&mut world, |_| {
        for kind in [36_u32, 90, 91, 92, 93, 94, 95, 96] {
            assert_eq!(
                acacia_component_exists(FfiEntity::from(empty), kind),
                StatusCode::ComponentNotFound,
                "kind {kind} should be absent on empty entity"
            );
            assert_eq!(
                acacia_component_exists(FfiEntity::from(full), kind),
                StatusCode::Ok,
                "kind {kind} should be found on populated entity"
            );
        }
    })
    .unwrap();
}

#[test]
fn asset_and_runtime_skin_c_abi_exports_round_trip_and_validate() {
    crate::register();
    let (mut world, skel_id, skin_id, clip_id) = setup_skeletal_world();
    let skel_bytes = *skel_id.value().as_bytes();
    let skin_bytes = *skin_id.value().as_bytes();
    let clip_bytes = *clip_id.value().as_bytes();

    enter_world(&mut world, |_| {
        let mut dur = 0.0_f32;
        assert_eq!(
            acacia_animation_clip2d_duration(Some(&clip_bytes), Out::from(&mut dur)),
            StatusCode::Ok
        );
        assert_eq!(dur, 0.75);

        let mut count = 0_u32;
        assert_eq!(
            acacia_skeleton2d_asset_bone_count(Some(&skel_bytes), Out::from(&mut count)),
            StatusCode::Ok
        );
        assert_eq!(count, 2);
        assert_eq!(
            acacia_skeleton2d_asset_slot_count(Some(&skel_bytes), Out::from(&mut count)),
            StatusCode::Ok
        );
        assert_eq!(count, 1);

        let mut idx = -99_i32;
        assert_eq!(
            // SAFETY: `"arm"` points to 3 valid UTF-8 bytes.
            unsafe {
                acacia_skeleton2d_asset_get_bone_index(Some(&skel_bytes), b"arm".as_ptr(), 3, Out::from(&mut idx))
            },
            StatusCode::Ok
        );
        assert_eq!(idx, 1);

        assert_eq!(
            // SAFETY: `"arm_ik"` points to 6 valid UTF-8 bytes.
            unsafe {
                acacia_skeleton2d_asset_get_ik_constraint_index(
                    Some(&skel_bytes),
                    b"arm_ik".as_ptr(),
                    6,
                    Out::from(&mut idx),
                )
            },
            StatusCode::Ok
        );
        assert_eq!(idx, 0);

        let mut has = 0_u8;
        let mut sub_id = [0_u8; 16];
        assert_eq!(
            // SAFETY: `"slash"` points to 5 valid UTF-8 bytes.
            unsafe {
                acacia_skeleton2d_asset_get_clip(
                    Some(&skel_bytes),
                    b"slash".as_ptr(),
                    5,
                    Out::from(&mut has),
                    Out::from(&mut sub_id),
                )
            },
            StatusCode::Ok
        );
        assert_eq!(has, 1);
        assert_eq!(sub_id, clip_bytes);

        assert_eq!(
            // SAFETY: `"gold"` points to 4 valid UTF-8 bytes.
            unsafe {
                acacia_skeleton2d_asset_get_skin(
                    Some(&skel_bytes),
                    b"gold".as_ptr(),
                    4,
                    Out::from(&mut has),
                    Out::from(&mut sub_id),
                )
            },
            StatusCode::Ok
        );
        assert_eq!(has, 1);
        assert_eq!(sub_id, skin_bytes);

        // RuntimeSkin2D lifecycle + double-release safety.
        let mut cs_handle = 0_u64;
        assert_eq!(
            acacia_runtime_skin2d_create(Some(&skel_bytes), Out::from(&mut cs_handle)),
            StatusCode::Ok
        );
        assert_ne!(cs_handle, 0);
        assert_eq!(
            acacia_runtime_skin2d_add_skin(cs_handle, Some(&skin_bytes)),
            StatusCode::Ok
        );
        assert_eq!(acacia_runtime_skin2d_clear(cs_handle), StatusCode::Ok);
        assert_eq!(acacia_runtime_skin2d_release(cs_handle), StatusCode::Ok);
        assert_eq!(
            acacia_runtime_skin2d_clear(cs_handle),
            StatusCode::InvalidArgument,
            "operating on a released RuntimeSkin2D handle must return InvalidArgument"
        );
    })
    .unwrap();
}

#[test]
fn track_tuning_rejects_inactive_tracks_and_out_of_bounds_clear_and_marks_rejected_then_empty() {
    crate::register();
    let (mut world, skel_id, _, clip_id) = setup_skeletal_world();
    let entity = world.spawn();
    world.add_component(entity, Animator2D::default());
    let ffi_e = FfiEntity::from(entity);
    let skel_bytes = *skel_id.value().as_bytes();
    let clip_bytes = *clip_id.value().as_bytes();

    enter_world(&mut world, |_| {
        assert_eq!(acacia_animator2d_set_skeleton(ffi_e, Some(&skel_bytes)), StatusCode::Ok);

        // Empty track 0 must refuse set_track_alpha, set_track_speed, and seek_track.
        assert_eq!(
            acacia_animator2d_set_track_alpha(ffi_e, 0, 0.5),
            StatusCode::InvalidArgument,
            "set_track_alpha on an inactive track must fail with InvalidArgument"
        );
        assert_eq!(
            acacia_animator2d_set_track_speed(ffi_e, 0, 1.5),
            StatusCode::InvalidArgument,
            "set_track_speed on an inactive track must fail with InvalidArgument"
        );
        assert_eq!(
            acacia_animator2d_seek_track(ffi_e, 0, 0.2),
            StatusCode::InvalidArgument,
            "seek_track on an inactive track must fail with InvalidArgument"
        );
        assert_eq!(
            acacia_animator2d_clear_track(ffi_e, 999),
            StatusCode::InvalidArgument,
            "clear_track past MAX_TRACKS_2D must fail with InvalidArgument"
        );

        // Deferred PlayTrack -> ClearTrack -> ThenEmptyTrack: ThenEmptyTrack's predecessor
        // disappears before apply, so its pre-issued handle must settle to Rejected (never stuck Active).
        enter_deferred();
        let mut played = FfiPlaybackHandle { id: 0 };
        assert_eq!(
            acacia_animator2d_play_track(
                ffi_e,
                0,
                Some(&clip_bytes),
                0,
                0,
                1.0,
                0,
                0.0,
                linear_ease(),
                0,
                Out::from(&mut played),
            ),
            StatusCode::Ok
        );
        assert_eq!(acacia_animator2d_clear_track(ffi_e, 0), StatusCode::Ok);

        let mut orphaned_empty = FfiPlaybackHandle { id: 0 };
        assert_eq!(
            acacia_animator2d_then_empty_track(ffi_e, played, 0.1, linear_ease(), 0.0, Out::from(&mut orphaned_empty),),
            StatusCode::Ok
        );
        exit_deferred();
    })
    .unwrap();

    flush_domain_commands(&mut world);

    enter_world(&mut world, |_| {
        let mut status = FfiPlaybackStatus {
            result: u8::MAX,
            contribution: u8::MAX,
        };
        assert_eq!(
            acacia_animator2d_query_playback(
                ffi_e,
                FfiPlaybackHandle {
                    id: 2, // second issued handle (`orphaned_empty`)
                },
                Out::from(&mut status),
            ),
            StatusCode::Ok
        );
        assert_eq!(
            status.result,
            PlaybackResult::Rejected as u8,
            "deferred then_empty_track whose predecessor was cleared must transition to Rejected"
        );
        assert_eq!(status.contribution, PlaybackContribution::None as u8);
    })
    .unwrap();
    clear_domain_commands();
}

#[test]
fn deferred_checked_writes_and_companion_component_exports_round_trip() {
    crate::register();
    let (mut world, skel_id, _, clip_id) = setup_skeletal_world();
    let entity = world.spawn();
    let body = world.spawn();
    world.add_component(entity, Animator2D::default());
    world.add_component(entity, SkeletonRenderer::default());
    world.add_component(entity, SkeletonShadowCaster::default());
    world.add_component(entity, SocketAttachment2D::default());
    world.add_component(entity, TransformAnimationTarget2D::default());
    world.add_component(entity, SkeletonCollider::default());
    world.add_component(entity, RagdollMapping2D::default());

    let ffi_e = FfiEntity::from(entity);
    let skel_bytes = *skel_id.value().as_bytes();
    let clip_bytes = *clip_id.value().as_bytes();

    enter_world(&mut world, |_| {
        assert_eq!(acacia_animator2d_set_skeleton(ffi_e, Some(&skel_bytes)), StatusCode::Ok);
        let mut handle = FfiPlaybackHandle { id: 0 };
        assert_eq!(
            acacia_animator2d_play_track(
                ffi_e,
                0,
                Some(&clip_bytes),
                1,
                0,
                1.0,
                0,
                0.0,
                linear_ease(),
                0,
                Out::from(&mut handle),
            ),
            StatusCode::Ok
        );

        begin_script_overlay();
        enter_deferred();

        assert_eq!(
            acacia_animator2d_set_speed(ffi_e, f32::NAN),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_animator2d_set_speed(ffi_e, 2.25), StatusCode::Ok);
        let mut speed = 0.0_f32;
        assert_eq!(
            acacia_animator2d_get_speed(ffi_e, Out::from(&mut speed)),
            StatusCode::Ok
        );
        assert_eq!(speed, 2.25);

        assert_eq!(acacia_animator2d_set_track_alpha(ffi_e, 0, 0.75), StatusCode::Ok);
        let mut has_alpha = 0_u8;
        let mut alpha = 0.0_f32;
        assert_eq!(
            acacia_animator2d_get_track_alpha(ffi_e, 0, Out::from(&mut has_alpha), Out::from(&mut alpha)),
            StatusCode::Ok
        );
        assert_eq!((has_alpha, alpha), (1, 0.75));

        assert_eq!(
            acacia_animator2d_set_ik_mix(ffi_e, 0, 0.5, 0.0, 2),
            StatusCode::InvalidArgument,
            "bend_direction != -1 and != 1 must be rejected"
        );
        assert_eq!(acacia_animator2d_set_ik_mix(ffi_e, 0, 0.5, 0.0, -1), StatusCode::Ok);

        // SAFETY: `Color` is four `f32` in order, and every bit pattern is one.
        let bad_color = unsafe { core::mem::transmute::<[f32; 4], Color>([2.0, 0.0, 0.0, 1.0]) };
        assert_eq!(
            acacia_skeleton_renderer_set_color(ffi_e, In::from(&bad_color)),
            StatusCode::InvalidArgument
        );
        let good_color = Color::new(0.25, 0.5, 0.75, 1.0);
        assert_eq!(
            acacia_skeleton_renderer_set_color(ffi_e, In::from(&good_color)),
            StatusCode::Ok
        );
        let mut read_color = Color::BLACK;
        assert_eq!(
            acacia_skeleton_renderer_get_color(ffi_e, Out::from(&mut read_color)),
            StatusCode::Ok
        );
        assert_eq!(read_color, good_color);

        let tex = FfiTextureRef::from(acacia_core::TextureRef::default());
        assert_eq!(
            acacia_skeleton_renderer_set_texture_override(ffi_e, In::from(&tex)),
            StatusCode::Ok
        );

        let seps = [3_u16, 1, 3];
        assert_eq!(
            // SAFETY: `seps` has 3 valid `u16` elements.
            unsafe { acacia_skeleton_renderer_set_separator_slots(ffi_e, seps.as_ptr(), 3) },
            StatusCode::Ok
        );
        let mut sep_out = [0_u16; 4];
        let mut sep_len = 0_u32;
        assert_eq!(
            // SAFETY: `sep_out` has 4 writable `u16` elements.
            unsafe {
                acacia_skeleton_renderer_get_separator_slots(ffi_e, sep_out.as_mut_ptr(), 4, Out::from(&mut sep_len))
            },
            StatusCode::Ok
        );
        assert_eq!(sep_len, 2);
        assert_eq!(&sep_out[..2], &[1, 3]);

        assert_eq!(
            // SAFETY: `"hull"` points to 4 valid UTF-8 bytes.
            unsafe { acacia_skeleton_shadow_caster_set_source_slot(ffi_e, b"hull".as_ptr(), 4) },
            StatusCode::Ok
        );
        assert_eq!(
            // SAFETY: `"arm"` points to 3 valid UTF-8 bytes.
            unsafe { acacia_socket_attachment2d_set_bone_name(ffi_e, b"arm".as_ptr(), 3) },
            StatusCode::Ok
        );
        let offset = FfiVec2 { x: 4.0, y: -2.0 };
        assert_eq!(
            acacia_socket_attachment2d_set_offset_position(ffi_e, In::from(&offset)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_transform_animation_target2d_set_bone_index(ffi_e, 1),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_transform_animation_target2d_set_import_scale(ffi_e, 0.5),
            StatusCode::Ok
        );
        assert_eq!(acacia_skeleton_collider_set_is_trigger(ffi_e, 1), StatusCode::Ok);
        assert_eq!(
            // SAFETY: `"root"` points to 4 valid UTF-8 bytes.
            unsafe { acacia_ragdoll_mapping2d_push_bone(ffi_e, b"root".as_ptr(), 4, 1, FfiEntity::from(body), 0.8) },
            StatusCode::Ok
        );

        let _ = FfiColor {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 1.0,
        };

        exit_deferred();
        end_script_overlay();
    })
    .unwrap();

    flush_core_commands(&mut world);
    assert_eq!(world.get_component::<Animator2D>(entity).unwrap().speed(), 2.25);
    assert_eq!(
        world.get_component::<Animator2D>(entity).unwrap().get_track_alpha(0),
        Some(0.75)
    );
    assert_eq!(
        world
            .get_component::<SkeletonRenderer>(entity)
            .unwrap()
            .separator_slots(),
        &[1, 3]
    );
    assert_eq!(
        world.get_component::<RagdollMapping2D>(entity).unwrap().bones().len(),
        1
    );
    clear_commands();
}

#[test]
fn runtime_skin2d_release_from_unbound_thread_frees_entry() {
    let (mut world, skel_id, skin_id, _) = setup_skeletal_world();
    let skel_bytes = *skel_id.value().as_bytes();
    let skin_bytes = *skin_id.value().as_bytes();

    let handle = enter_world(&mut world, |_| {
        let mut h = 0_u64;
        assert_eq!(
            acacia_runtime_skin2d_create(Some(&skel_bytes), Out::from(&mut h)),
            StatusCode::Ok
        );
        assert_ne!(h, 0);
        assert_eq!(acacia_runtime_skin2d_add_skin(h, Some(&skin_bytes)), StatusCode::Ok);
        h
    })
    .unwrap();

    assert_eq!(world.get_resource::<RuntimeSkinTable2D>().unwrap().len(), 1);

    let status = std::thread::spawn(move || acacia_runtime_skin2d_release(handle))
        .join()
        .expect("unbound release thread");
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(
        world.get_resource::<RuntimeSkinTable2D>().unwrap().len(),
        0,
        "releasing a RuntimeSkin2D from a thread without a bound world must free its store entry"
    );
}

#[test]
fn runtime_skin2d_handle_from_first_world_never_touches_second_world() {
    let (mut world1, skel1, skin1, _) = setup_skeletal_world();
    let (mut world2, skel2, skin2, _) = setup_skeletal_world();
    let skel1_bytes = *skel1.value().as_bytes();
    let skin1_bytes = *skin1.value().as_bytes();
    let skel2_bytes = *skel2.value().as_bytes();
    let skin2_bytes = *skin2.value().as_bytes();

    let h1 = enter_world(&mut world1, |_| {
        let mut h = 0_u64;
        assert_eq!(
            acacia_runtime_skin2d_create(Some(&skel1_bytes), Out::from(&mut h)),
            StatusCode::Ok
        );
        assert_eq!(acacia_runtime_skin2d_add_skin(h, Some(&skin1_bytes)), StatusCode::Ok);
        h
    })
    .unwrap();

    let h2 = enter_world(&mut world2, |_| {
        let mut h = 0_u64;
        assert_eq!(
            acacia_runtime_skin2d_create(Some(&skel2_bytes), Out::from(&mut h)),
            StatusCode::Ok
        );
        assert_eq!(acacia_runtime_skin2d_add_skin(h, Some(&skin2_bytes)), StatusCode::Ok);
        h
    })
    .unwrap();

    // While both worlds live, using world1's handle inside world2 must fail and leave h2 intact.
    enter_world(&mut world2, |_| {
        assert_eq!(
            acacia_runtime_skin2d_clear(h1),
            StatusCode::InvalidArgument,
            "a RuntimeSkin2D handle from world1 must not clear a skin in world2"
        );
        assert_eq!(
            acacia_runtime_skin2d_add_skin(h1, Some(&skin2_bytes)),
            StatusCode::InvalidArgument
        );
    })
    .unwrap();

    // After world1 is dropped, operations on h1 must report WorldDropped (NotReady) and never touch h2.
    drop(world1);
    enter_world(&mut world2, |_| {
        assert_eq!(
            acacia_runtime_skin2d_clear(h1),
            StatusCode::NotReady,
            "a RuntimeSkin2D handle whose owning world was dropped must answer NotReady (WorldDropped)"
        );
        let mut removed = 0_u8;
        assert_eq!(
            // SAFETY: `"tip"` points to 3 valid UTF-8 bytes.
            unsafe { acacia_runtime_skin2d_remove_slot_entry(h2, 0, b"tip".as_ptr(), 3, Out::from(&mut removed)) },
            StatusCode::Ok
        );
        assert_eq!(removed, 1, "world2 skin entry must remain untouched");
    })
    .unwrap();

    assert_eq!(acacia_runtime_skin2d_release(h1), StatusCode::Ok);
    assert_eq!(acacia_runtime_skin2d_release(h2), StatusCode::Ok);
}

#[test]
fn runtime_skin2d_bound_to_animator_survives_finalizer_until_unbound() {
    let (mut world, skel_id, skin_id, _) = setup_skeletal_world();
    let skel_bytes = *skel_id.value().as_bytes();
    let skin_bytes = *skin_id.value().as_bytes();

    let entity = world.spawn();
    let skel_handle = world
        .get_resource::<AssetServer>()
        .unwrap()
        .get_handle::<Skeleton2D>(skel_id)
        .unwrap();
    let skel_arc = skel_handle.get().expect("loaded skeleton");
    let mut anim = acacia_animation2d::engine::animator_2d_new(skel_handle);
    let mut pose = acacia_animation2d::skeleton::SkeletonPose2D::new(&skel_arc);
    pose.evaluate_world_transforms(&skel_arc);
    *acacia_animation2d::engine::animator_2d_pose_mut(&mut anim) = pose;
    world.add_component(entity, anim);
    let ffi_e = FfiEntity::from(entity);

    let handle = enter_world(&mut world, |_| {
        let mut h = 0_u64;
        assert_eq!(
            acacia_runtime_skin2d_create(Some(&skel_bytes), Out::from(&mut h)),
            StatusCode::Ok
        );
        assert_eq!(acacia_runtime_skin2d_add_skin(h, Some(&skin_bytes)), StatusCode::Ok);
        assert_eq!(acacia_animator2d_set_runtime_skin(ffi_e, h), StatusCode::Ok);
        assert_eq!(
            // SAFETY: `"tip"` points to 3 valid UTF-8 bytes.
            unsafe { acacia_animator2d_set_slot_attachment(ffi_e, 0, 1, b"tip".as_ptr(), 3) },
            StatusCode::Ok
        );
        let mut has = 0_u8;
        let mut pos = FfiVec2 { x: 0.0, y: 0.0 };
        let mut rot = 0.0_f32;
        let mut scale = FfiVec2 { x: 0.0, y: 0.0 };
        assert_eq!(
            acacia_animator2d_sample_point_attachment(
                ffi_e,
                0,
                Out::from(&mut has),
                Out::from(&mut pos),
                Out::from(&mut rot),
                Out::from(&mut scale),
            ),
            StatusCode::Ok
        );
        assert_eq!(has, 1, "point attachment from bound RuntimeSkin2D must resolve");
        h
    })
    .unwrap();

    // Simulate the C# GC finalizer running on an unbound background thread while `entity` still uses the skin.
    let status = std::thread::spawn(move || acacia_runtime_skin2d_finalize(handle))
        .join()
        .expect("finalizer thread");
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(
        world.get_resource::<RuntimeSkinTable2D>().unwrap().len(),
        1,
        "finalized RuntimeSkin2D must stay alive while bound to Animator2D"
    );

    enter_world(&mut world, |_| {
        let mut has = 0_u8;
        let mut pos = FfiVec2 { x: 0.0, y: 0.0 };
        let mut rot = 0.0_f32;
        let mut scale = FfiVec2 { x: 0.0, y: 0.0 };
        assert_eq!(
            acacia_animator2d_sample_point_attachment(
                ffi_e,
                0,
                Out::from(&mut has),
                Out::from(&mut pos),
                Out::from(&mut rot),
                Out::from(&mut scale),
            ),
            StatusCode::Ok
        );
        assert_eq!(
            has, 1,
            "bound RuntimeSkin2D whose C# object was finalized must still resolve"
        );

        // Once the animator unbinds the skin, the finalized slot is freed immediately.
        assert_eq!(acacia_animator2d_clear_skin(ffi_e), StatusCode::Ok);
    })
    .unwrap();
    assert_eq!(
        world.get_resource::<RuntimeSkinTable2D>().unwrap().len(),
        0,
        "unbinding the last Animator2D from a finalized RuntimeSkin2D must free its store entry"
    );

    // By contrast, an explicit Dispose (`acacia_runtime_skin2d_release`) removes a bound skin immediately.
    let explicit_handle = enter_world(&mut world, |_| {
        let mut h = 0_u64;
        assert_eq!(
            acacia_runtime_skin2d_create(Some(&skel_bytes), Out::from(&mut h)),
            StatusCode::Ok
        );
        assert_eq!(acacia_runtime_skin2d_add_skin(h, Some(&skin_bytes)), StatusCode::Ok);
        assert_eq!(acacia_animator2d_set_runtime_skin(ffi_e, h), StatusCode::Ok);
        assert_eq!(
            // SAFETY: `"tip"` points to 3 valid UTF-8 bytes.
            unsafe { acacia_animator2d_set_slot_attachment(ffi_e, 0, 1, b"tip".as_ptr(), 3) },
            StatusCode::Ok
        );
        h
    })
    .unwrap();

    assert_eq!(acacia_runtime_skin2d_release(explicit_handle), StatusCode::Ok);
    assert_eq!(
        world.get_resource::<RuntimeSkinTable2D>().unwrap().len(),
        0,
        "explicit Dispose must release the store entry immediately even while bound"
    );
    enter_world(&mut world, |_| {
        let mut has = 0_u8;
        let mut pos = FfiVec2 { x: 0.0, y: 0.0 };
        let mut rot = 0.0_f32;
        let mut scale = FfiVec2 { x: 0.0, y: 0.0 };
        assert_eq!(
            acacia_animator2d_sample_point_attachment(
                ffi_e,
                0,
                Out::from(&mut has),
                Out::from(&mut pos),
                Out::from(&mut rot),
                Out::from(&mut scale),
            ),
            StatusCode::Ok
        );
        assert_eq!(
            has, 0,
            "explicitly disposed RuntimeSkin2D must stop resolving on Animator2D"
        );
    })
    .unwrap();
}
