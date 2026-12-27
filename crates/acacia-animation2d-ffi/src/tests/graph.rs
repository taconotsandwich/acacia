use std::sync::Arc;

use acacia_animation_core::{
    AnimationNodeId, AnimationParameterDescriptor, AnimationParameterId, AnimationParameterKind,
    AnimationSlotDescriptor, AnimationSlotId, LoopMode,
};
use acacia_animation2d::graph::{
    AnimationGraph2DDescriptor, AnimationNode2DDescriptor, AnimationState2DDescriptor, compile_descriptor_2d,
};
use acacia_animation2d::montage::{
    BlendParams2D, Montage2DDescriptor, Montage2DSectionDescriptor, MontageInterruption2D,
};
use acacia_animation2d::skeleton::{
    BoneData2D, BoneInheritMode, BonePose2D, SKELETON2D_FORMAT_VERSION, Skeleton2DLoader, SlotBlendMode, SlotData2D,
    StoredSkeleton2D, StoredSkin2D, encode_skeleton_2d,
};
use acacia_animation2d::{AnimationPlugin2D, Animator2D, engine};
use acacia_app::App;
use acacia_core::{AssetId, Color};
use acacia_ffi_abi::Out;
use acacia_loader::handle::UntypedHandle;
use acacia_loader::{AssetLoader, Handle, LoadContext};
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{FfiEntity, FfiPlaybackHandle, StatusCode};
use acacia_scripting_ffi::ffi::curve::FfiEase;
use acacia_value::Value;

use crate::*;

#[test]
fn ffi_graph_parameters_states_and_montages_round_trip() {
    crate::register();
    let mut app = App::new();
    app.add_plugin(AnimationPlugin2D);
    app.add_resource(acacia_app::Time::default());

    let skel_id = AssetId::new();
    let graph_id = AssetId::new();
    let montage_id = AssetId::new();
    let clip_id = AssetId::new();

    let skel_bytes = encode_skeleton_2d(&StoredSkeleton2D {
        version: SKELETON2D_FORMAT_VERSION,
        name: "rig".into(),
        bones: vec![BoneData2D {
            name: "root".into(),
            parent: None,
            length: 0.0,
            setup: BonePose2D::IDENTITY,
            inherit: BoneInheritMode::Normal,
            skin_required: false,
        }],
        slots: vec![SlotData2D {
            name: "body".into(),
            bone: 0,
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
        ik_constraints: Vec::new(),
        transform_constraints: Vec::new(),
        path_constraints: Vec::new(),
        physics_constraints: Vec::new(),
        named_skins: Vec::new(),
        named_clips: Vec::new(),
    })
    .unwrap();
    let skel = Skeleton2DLoader
        .load(&skel_bytes, &mut LoadContext::new(skel_id))
        .unwrap();

    let graph = compile_descriptor_2d(&AnimationGraph2DDescriptor {
        skeleton_id: skel_id,
        parameters: vec![
            AnimationParameterDescriptor {
                id: AnimationParameterId(1),
                name: "speed".into(),
                kind: AnimationParameterKind::Float,
                default_value: Value::Float(1.0),
            },
            AnimationParameterDescriptor {
                id: AnimationParameterId(2),
                name: "grounded".into(),
                kind: AnimationParameterKind::Bool,
                default_value: Value::Bool(true),
            },
            AnimationParameterDescriptor {
                id: AnimationParameterId(3),
                name: "combo".into(),
                kind: AnimationParameterKind::Int,
                default_value: Value::Int(2),
            },
            AnimationParameterDescriptor {
                id: AnimationParameterId(4),
                name: "fire".into(),
                kind: AnimationParameterKind::Trigger,
                default_value: Value::Bool(false),
            },
        ],
        slots: vec![AnimationSlotDescriptor {
            id: AnimationSlotId(1),
            name: "upper".into(),
        }],
        nodes: vec![
            AnimationNode2DDescriptor::Clip {
                id: AnimationNodeId(1),
                clip_id,
                loop_mode: LoopMode::Loop,
                speed: 1.0,
                speed_parameter: None,
            },
            AnimationNode2DDescriptor::PlaybackChannel {
                id: AnimationNodeId(2),
                states: vec![AnimationState2DDescriptor {
                    name: "idle".into(),
                    pose: AnimationNodeId(1),
                    tags: Vec::new(),
                }],
            },
            AnimationNode2DDescriptor::MontageSlot {
                id: AnimationNodeId(3),
                slot: AnimationSlotId(1),
                source: AnimationNodeId(2),
                mask: None,
            },
        ],
        output: AnimationNodeId(3),
        source_nodes: Vec::new(),
    })
    .unwrap();

    let montage = Montage2DDescriptor {
        slot: "upper".into(),
        blend_in: BlendParams2D::default(),
        blend_out: BlendParams2D::default(),
        blend_out_trigger: 0.0,
        interruption: MontageInterruption2D::default(),
        sections: vec![Montage2DSectionDescriptor {
            name: "slash".into(),
            clip: clip_id,
            clip_start: 0.0,
            clip_end: 0.5,
            next_section: None,
            speed: 1.0,
            events: Vec::new(),
        }],
    }
    .compile(|_| Some(0.5))
    .unwrap();

    let entity = app.world.spawn();
    let mut anim = engine::animator_2d_new(Handle::from_loaded(skel_id, Arc::new(skel)));
    engine::animator_2d_set_graph_handle(&mut anim, Handle::from_loaded(graph_id, Arc::new(graph)));
    app.world.add_component(entity, anim);
    app.schedule
        .run_frame(&mut app.world, acacia_ecs::FrameExecution::UpdateOnly);

    let ffi_entity = FfiEntity::from(entity);
    let montage_handle_id = acacia_scripting_core::assets::alloc_asset_handle(UntypedHandle::from_typed(
        &Handle::from_loaded(montage_id, Arc::new(montage)),
    ));

    enter_world(&mut app.world, |_| {
        let mut out_id = [0u8; 16];
        assert_eq!(
            acacia_animator2d_graph(ffi_entity, Out::from(&mut out_id)),
            StatusCode::Ok
        );
        assert_eq!(AssetId::from_uuid(uuid::Uuid::from_bytes(out_id)), graph_id);

        let speed = b"speed";
        let mut kind = 255u8;
        // SAFETY: `speed` points to 5 valid UTF-8 bytes.
        let status = unsafe { acacia_animator2d_parameter_kind(ffi_entity, speed.as_ptr(), 5, Out::from(&mut kind)) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(kind, 0);

        // SAFETY: `speed` points to 5 valid UTF-8 bytes.
        let status = unsafe { acacia_animator2d_set_float(ffi_entity, speed.as_ptr(), 5, 2.5) };
        assert_eq!(status, StatusCode::Ok);
        let mut fval = 0.0f32;
        // SAFETY: `speed` points to 5 valid UTF-8 bytes.
        let status = unsafe { acacia_animator2d_get_float(ffi_entity, speed.as_ptr(), 5, Out::from(&mut fval)) };
        assert_eq!(status, StatusCode::Ok);
        assert!((fval - 2.5).abs() < 1e-5);

        let grounded = b"grounded";
        // SAFETY: `grounded` points to 8 valid UTF-8 bytes.
        let status = unsafe { acacia_animator2d_set_bool(ffi_entity, grounded.as_ptr(), 8, 0) };
        assert_eq!(status, StatusCode::Ok);
        let mut bval = 1u8;
        // SAFETY: `grounded` points to 8 valid UTF-8 bytes.
        let status = unsafe { acacia_animator2d_get_bool(ffi_entity, grounded.as_ptr(), 8, Out::from(&mut bval)) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(bval, 0);

        let combo = b"combo";
        // SAFETY: `combo` points to 5 valid UTF-8 bytes.
        let status = unsafe { acacia_animator2d_set_int(ffi_entity, combo.as_ptr(), 5, 7) };
        assert_eq!(status, StatusCode::Ok);
        let mut ival = 0i32;
        // SAFETY: `combo` points to 5 valid UTF-8 bytes.
        let status = unsafe { acacia_animator2d_get_int(ffi_entity, combo.as_ptr(), 5, Out::from(&mut ival)) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(ival, 7);

        let fire = b"fire";
        // SAFETY: `fire` points to 4 valid UTF-8 bytes.
        let status = unsafe { acacia_animator2d_set_trigger(ffi_entity, fire.as_ptr(), 4) };
        assert_eq!(status, StatusCode::Ok);

        // Owned float override and release.
        // SAFETY: `speed` points to 5 valid UTF-8 bytes.
        let status = unsafe { acacia_animator2d_set_owned_float(ffi_entity, 99, speed.as_ptr(), 5, 9.0) };
        assert_eq!(status, StatusCode::Ok);
        // SAFETY: `speed` points to 5 valid UTF-8 bytes.
        let status = unsafe { acacia_animator2d_get_float(ffi_entity, speed.as_ptr(), 5, Out::from(&mut fval)) };
        assert_eq!(status, StatusCode::Ok);
        assert!((fval - 9.0).abs() < 1e-5);
        assert_eq!(
            acacia_animator2d_release_playback_owner(ffi_entity, 99, 0),
            StatusCode::Ok
        );
        // SAFETY: `speed` points to 5 valid UTF-8 bytes.
        let status = unsafe { acacia_animator2d_get_float(ffi_entity, speed.as_ptr(), 5, Out::from(&mut fval)) };
        assert_eq!(status, StatusCode::Ok);
        assert!((fval - 2.5).abs() < 1e-5);

        // State playback & seek.
        let mut state_handle = FfiPlaybackHandle { id: 0 };
        assert_eq!(
            acacia_animator2d_play_state(
                ffi_entity,
                2,
                0,
                0.1,
                FfiEase {
                    tag: 0,
                    a: 0,
                    b: 0,
                    c: 0,
                    d: 0,
                },
                0,
                0,
                0,
                Out::from(&mut state_handle),
            ),
            StatusCode::Ok
        );
        assert_ne!(state_handle.id, 0);
        assert_eq!(acacia_animator2d_seek_state(ffi_entity, 2, 0, 0.5, 0), StatusCode::Ok);

        // Montage playback & slot query.
        let mut montage_playback = FfiPlaybackHandle { id: 0 };
        assert_eq!(
            acacia_animator2d_play_montage_authored(
                ffi_entity,
                montage_handle_id,
                1.0,
                0,
                Out::from(&mut montage_playback),
            ),
            StatusCode::Ok
        );
        assert_ne!(montage_playback.id, 0);
        let slot = b"upper";
        let mut active = 0u8;
        // SAFETY: `slot` points to 5 valid UTF-8 bytes.
        let status =
            unsafe { acacia_animator2d_is_montage_active(ffi_entity, slot.as_ptr(), 5, Out::from(&mut active)) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(active, 1);
    })
    .unwrap();

    let _ = acacia_scripting_core::assets::release_asset_handle(montage_handle_id);
    let _ = app.world.get_component::<Animator2D>(entity);
}

#[test]
fn ffi_graph_deferred_overlay_nil_and_invalid_owned_rejections() {
    use acacia_scripting_core::script_commands::{
        begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred,
    };
    use acacia_scripting_ffi::domain_commands::{clear_domain_commands, flush_domain_commands};

    crate::register();
    clear_domain_commands();
    let mut app = App::new();
    app.add_plugin(AnimationPlugin2D);
    app.add_resource(acacia_app::Time::default());

    let skel_id = AssetId::new();
    let graph_id_1 = AssetId::new();
    let graph_id_2 = AssetId::new();
    let skel_bytes = encode_skeleton_2d(&StoredSkeleton2D {
        version: SKELETON2D_FORMAT_VERSION,
        name: "rig".into(),
        bones: vec![BoneData2D {
            name: "root".into(),
            parent: None,
            length: 0.0,
            setup: BonePose2D::IDENTITY,
            inherit: BoneInheritMode::Normal,
            skin_required: false,
        }],
        slots: Vec::new(),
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
        ik_constraints: Vec::new(),
        transform_constraints: Vec::new(),
        path_constraints: Vec::new(),
        physics_constraints: Vec::new(),
        named_skins: Vec::new(),
        named_clips: Vec::new(),
    })
    .unwrap();
    let skel = Skeleton2DLoader
        .load(&skel_bytes, &mut LoadContext::new(skel_id))
        .unwrap();
    let graph = compile_descriptor_2d(&AnimationGraph2DDescriptor {
        skeleton_id: skel_id,
        parameters: vec![
            AnimationParameterDescriptor {
                id: AnimationParameterId(1),
                name: "speed".into(),
                kind: AnimationParameterKind::Float,
                default_value: Value::Float(1.0),
            },
            AnimationParameterDescriptor {
                id: AnimationParameterId(2),
                name: "flag".into(),
                kind: AnimationParameterKind::Bool,
                default_value: Value::Bool(false),
            },
        ],
        slots: Vec::new(),
        nodes: vec![AnimationNode2DDescriptor::RestPose { id: AnimationNodeId(1) }],
        output: AnimationNodeId(1),
        source_nodes: Vec::new(),
    })
    .unwrap();

    let entity = app.world.spawn();
    let dead_entity = app.world.spawn();
    app.world.despawn(dead_entity);
    let mut anim = engine::animator_2d_new(Handle::from_loaded(skel_id, Arc::new(skel)));
    engine::animator_2d_set_graph_handle(&mut anim, Handle::from_loaded(graph_id_1, Arc::new(graph)));
    app.world.add_component(entity, anim);
    app.schedule
        .run_frame(&mut app.world, acacia_ecs::FrameExecution::UpdateOnly);

    let ffi_e = FfiEntity::from(entity);
    let ffi_dead = FfiEntity::from(dead_entity);
    let nil_bytes = [0u8; 16];
    let graph_2_bytes = *graph_id_2.value().as_bytes();

    enter_world(&mut app.world, |_| {
        assert_eq!(
            acacia_animator2d_set_graph(ffi_e, Some(&nil_bytes)),
            StatusCode::InvalidArgument,
            "acacia_animator2d_set_graph must reject AssetId::NIL"
        );
        let flag = b"flag";
        // SAFETY: `flag` points to 4 valid UTF-8 bytes.
        let status = unsafe { acacia_animator2d_set_bool(ffi_e, flag.as_ptr(), 4, 2) };
        assert_eq!(
            status,
            StatusCode::InvalidArgument,
            "acacia_animator2d_set_bool must reject non-0/1 bool byte"
        );

        begin_script_overlay();
        enter_deferred();

        let speed = b"speed";
        // SAFETY: `speed` points to 5 valid UTF-8 bytes.
        let status = unsafe { acacia_animator2d_set_owned_float(ffi_e, 55, speed.as_ptr(), 5, f32::NAN) };
        assert_eq!(
            status,
            StatusCode::InvalidArgument,
            "deferred set_owned_float must reject NaN immediately"
        );
        // SAFETY: `speed` points to 5 valid UTF-8 bytes.
        let status = unsafe { acacia_animator2d_set_owned_float(ffi_e, 55, speed.as_ptr(), 5, 6.25) };
        assert_eq!(status, StatusCode::Ok);
        let mut fval = 0.0_f32;
        // SAFETY: `speed` points to 5 valid UTF-8 bytes.
        let status = unsafe { acacia_animator2d_get_float(ffi_e, speed.as_ptr(), 5, Out::from(&mut fval)) };
        assert_eq!(status, StatusCode::Ok);
        assert!(
            (fval - 6.25).abs() < 1e-5,
            "same-frame deferred get_float must observe owned override via overlay"
        );

        assert_eq!(acacia_animator2d_set_graph(ffi_e, Some(&graph_2_bytes)), StatusCode::Ok);
        let mut out_id = [0u8; 16];
        assert_eq!(acacia_animator2d_graph(ffi_e, Out::from(&mut out_id)), StatusCode::Ok);
        assert_eq!(
            AssetId::from_uuid(uuid::Uuid::from_bytes(out_id)),
            graph_id_2,
            "same-frame deferred acacia_animator2d_graph must read new graph id via overlay"
        );

        assert_eq!(
            acacia_animator2d_seek_state(ffi_dead, 1, 0, 0.5, 0),
            StatusCode::EntityDead
        );
        let sec = b"slash";
        // SAFETY: `sec` points to 5 valid UTF-8 bytes.
        let status = unsafe { acacia_animator2d_montage_jump(ffi_dead, FfiPlaybackHandle { id: 1 }, sec.as_ptr(), 5) };
        assert_eq!(status, StatusCode::EntityDead);

        exit_deferred();
        end_script_overlay();
    })
    .unwrap();

    flush_domain_commands(&mut app.world);
    assert_eq!(
        app.world
            .get_component::<Animator2D>(entity)
            .unwrap()
            .graph_instance()
            .id(),
        graph_id_2
    );
}
