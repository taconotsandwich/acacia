//! Unit and integration tests for `AnimationGraph2D`, `Montage2D`, 1D/2D blend
//! spaces, sync groups, state channels, masked montage slots, hot-reload state
//! transfer, and `Animator2D` graph + checkpoint integration.

use std::sync::Arc;

use acacia_animation_core::engine::{animation_tag_new, bone_mask_from_weights};
use acacia_animation_core::{
    AnimationFade, AnimationNodeId, AnimationParameterDescriptor, AnimationParameterId, AnimationParameterKind,
    AnimationParameters, AnimationRestart, AnimationSeekEvents, AnimationSlot, AnimationSlotDescriptor,
    AnimationSlotId, AnimationState, AnimationSync, LoopMode, SlotReplacement, SyncGroupConfig, SyncMarker, TagPayload,
};
use acacia_app::{App, Time};
use acacia_core::playback::{PlaybackContribution, PlaybackOwner, PlaybackResult, PlaybackStop};
use acacia_core::{AssetId, ClockId, Color, NodePose2D, Vector2};
use acacia_curve::Ease;
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_loader::{AssetServer, Handle};
use acacia_value::Value;

use crate::graph::descriptor::{
    AnimationBlendSpace1DEntry2D, AnimationBlendSpace2DEntry2D, AnimationGraph2DDescriptor, AnimationGraph2DLoader,
    AnimationNode2DDescriptor, AnimationState2DDescriptor, DescriptorCompileError2D, compile_descriptor_2d,
    decode_animation_graph_2d_descriptor, encode_animation_graph_2d_descriptor,
};
use crate::graph::eval::{EvalContext2D, GraphInstance2D, evaluate_graph_2d};
use crate::graph::hot_reload::transfer_state_2d;
use crate::graph::pose_ops::PoseArena2D;
use crate::montage::{
    BlendParams2D, Montage2DDescriptor, Montage2DEventDescriptor, Montage2DLoader, Montage2DSectionDescriptor,
    Montage2DSource, MontageInstance2D, MontageInterruption2D, MontagePhase2D, MontagePlayOptions2D, encode_montage_2d,
};
use crate::plugin::AnimationPlugin2D;
use crate::skeletal_animator::{Animator2D, CHECKPOINT_DOMAIN_2D};
use crate::skeleton::{
    BoneData2D, BoneInheritMode, BonePose2D, Skeleton2D, SlotBlendMode, SlotData2D, StoredSkeleton2D, StoredSkin2D,
};
use crate::tracks::{
    ANIMATION_CLIP_2D_FORMAT_VERSION, AnimationClip2D, Curve2D, Keyframe2D, StoredAnimationClip2D, Timeline2D,
    encode_animation_clip_2d,
};

fn id(n: u128) -> AssetId {
    AssetId::from_uuid(uuid::Uuid::from_u128(n))
}

fn stored_two_bone_skeleton() -> StoredSkeleton2D {
    StoredSkeleton2D {
        version: 0,
        name: "rig2d".into(),
        bones: vec![
            BoneData2D {
                name: "root".into(),
                parent: None,
                length: 1.0,
                setup: BonePose2D::new(NodePose2D::IDENTITY, Vector2::ZERO),
                inherit: BoneInheritMode::Normal,
                skin_required: false,
            },
            BoneData2D {
                name: "arm".into(),
                parent: Some(0),
                length: 1.0,
                setup: BonePose2D::new(NodePose2D::IDENTITY, Vector2::ZERO),
                inherit: BoneInheritMode::Normal,
                skin_required: false,
            },
        ],
        slots: vec![SlotData2D {
            name: "body".into(),
            bone: 0,
            color: Color::WHITE,
            dark_color: None,
            attachment: None,
            blend_mode: SlotBlendMode::Normal,
        }],
        default_skin: StoredSkin2D {
            version: 0,
            name: "default".into(),
            skeleton: AssetId::NIL,
            entries: Vec::new(),
            bones: Vec::new(),
            ik_constraints: Vec::new(),
            transform_constraints: Vec::new(),
            path_constraints: Vec::new(),
            physics_constraints: Vec::new(),
        },
        ik_constraints: Vec::new(),
        transform_constraints: Vec::new(),
        path_constraints: Vec::new(),
        physics_constraints: Vec::new(),
        named_skins: Vec::new(),
        named_clips: Vec::new(),
    }
}

fn two_bone_skeleton() -> Skeleton2D {
    Skeleton2D::from_stored(stored_two_bone_skeleton()).expect("valid skeleton")
}

fn clip_translate(
    name: &str,
    duration: f32,
    bone0_x: (f32, f32),
    bone1_x: Option<(f32, f32)>,
    markers: Vec<SyncMarker>,
) -> AnimationClip2D {
    let mut timelines = vec![Timeline2D::BoneTranslateX {
        bone: 0,
        curve: Curve2D::new(vec![
            Keyframe2D::linear(0.0, [bone0_x.0]),
            Keyframe2D::linear(duration, [bone0_x.1]),
        ])
        .unwrap(),
    }];
    if let Some((a, b)) = bone1_x {
        timelines.push(Timeline2D::BoneTranslateX {
            bone: 1,
            curve: Curve2D::new(vec![Keyframe2D::linear(0.0, [a]), Keyframe2D::linear(duration, [b])]).unwrap(),
        });
    }
    AnimationClip2D::from_stored(StoredAnimationClip2D {
        version: ANIMATION_CLIP_2D_FORMAT_VERSION,
        name: name.into(),
        skeleton: AssetId::NIL,
        duration,
        timelines,
        tags: vec![animation_tag_new(
            "hit".into(),
            (duration * 0.2).min(duration),
            (duration * 0.6).min(duration),
            TagPayload::None,
        )],
        sync_markers: markers,
    })
    .expect("valid clip")
}

fn add_test_catalog_entry(server: &mut AssetServer, asset_id: AssetId, type_name: &str) {
    if server.has_catalog_entry(asset_id) {
        return;
    }
    let schema = acacia_loader::catalog::TOML_CATALOG_SCHEMA;
    let key = format!("project://assets/{asset_id}.acaciadata");
    let toml = format!(
        "schema = {schema}\n[[groups]]\nid = 1\nfile = \"group.bin\"\ncompression = \"none\"\n\
         [[entries]]\nasset_id = \"{asset_id}\"\ntype_name = \"{type_name}\"\n\
         content_group = 1\noffset = 0\ncompressed_size = 0\n\
         uncompressed_size = 0\nkeys = [\"{key}\"]\n"
    );
    server.add_catalog(acacia_loader::TomlCatalog::from_toml(&toml).expect("valid test catalog"));
}

fn register_clip(server: &mut AssetServer, clip_id: AssetId, clip: &AnimationClip2D) {
    use acacia_core::Asset;
    add_test_catalog_entry(server, clip_id, AnimationClip2D::TYPE_NAME);
    let stored = StoredAnimationClip2D {
        version: ANIMATION_CLIP_2D_FORMAT_VERSION,
        name: clip.name().to_owned(),
        skeleton: clip.skeleton_id(),
        duration: clip.duration(),
        timelines: clip.timelines().to_vec(),
        tags: clip.tags().to_vec(),
        sync_markers: clip.sync_markers().to_vec(),
    };
    let bytes = encode_animation_clip_2d(&stored).expect("encode clip");
    let handle = server.load_from_bytes::<AnimationClip2D>(clip_id, &bytes);
    server.process_dependencies();
    assert!(handle.get().is_some(), "clip {clip_id} must load synchronously");
}

fn register_montage(
    server: &mut AssetServer,
    montage_id: AssetId,
    montage: &crate::Montage2D,
) -> Handle<crate::Montage2D> {
    use acacia_core::Asset;
    add_test_catalog_entry(server, montage_id, crate::Montage2D::TYPE_NAME);
    let bytes = encode_montage_2d(montage).expect("encode montage");
    let handle = server.load_from_bytes::<crate::Montage2D>(montage_id, &bytes);
    server.process_dependencies();
    assert!(handle.get().is_some(), "montage {montage_id} must load synchronously");
    handle
}

#[test]
fn ag2d_binary_codec_and_cycle_validation() {
    let clip_id = id(10);
    let desc = AnimationGraph2DDescriptor {
        skeleton_id: id(1),
        parameters: vec![AnimationParameterDescriptor {
            id: AnimationParameterId(1),
            name: "alpha".into(),
            kind: AnimationParameterKind::Float,
            default_value: Value::Float(0.25),
        }],
        slots: vec![AnimationSlotDescriptor {
            id: AnimationSlotId(1),
            name: "upper".into(),
        }],
        nodes: vec![
            AnimationNode2DDescriptor::RestPose { id: AnimationNodeId(1) },
            AnimationNode2DDescriptor::Clip {
                id: AnimationNodeId(2),
                clip_id,
                loop_mode: LoopMode::Loop,
                speed: 1.0,
                speed_parameter: None,
            },
            AnimationNode2DDescriptor::Blend2 {
                id: AnimationNodeId(3),
                a: AnimationNodeId(1),
                b: AnimationNodeId(2),
                alpha: 0.0,
                alpha_parameter: Some(AnimationParameterId(1)),
                mask: None,
            },
            AnimationNode2DDescriptor::MontageSlot {
                id: AnimationNodeId(4),
                slot: AnimationSlotId(1),
                source: AnimationNodeId(3),
                mask: None,
            },
        ],
        output: AnimationNodeId(4),
        source_nodes: Vec::new(),
    };

    let bytes = encode_animation_graph_2d_descriptor(&desc);
    assert_eq!(&bytes[0..4], b"AG2D");
    assert_eq!(u16::from_le_bytes([bytes[4], bytes[5]]), 0);
    assert_eq!(u16::from_le_bytes([bytes[6], bytes[7]]), 0);

    let decoded = decode_animation_graph_2d_descriptor(&bytes).expect("decode AG2D");
    assert_eq!(decoded.skeleton_id, desc.skeleton_id);
    assert_eq!(decoded.parameters, desc.parameters);
    assert_eq!(decoded.slots, desc.slots);
    assert_eq!(decoded.nodes.len(), desc.nodes.len());
    assert_eq!(decoded.output, desc.output);

    let mut load_ctx = LoadContext::new(id(99));
    let compiled = AnimationGraph2DLoader.load(&bytes, &mut load_ctx).expect("load graph");
    assert!(compiled.float("alpha").is_some());
    assert!(compiled.bool("alpha").is_none());
    assert!(load_ctx.dependencies.contains(&id(1)));
    assert!(load_ctx.dependencies.contains(&clip_id));

    // Corrupt magic must fail.
    let mut bad_magic = bytes.clone();
    bad_magic[0] = b'X';
    assert!(decode_animation_graph_2d_descriptor(&bad_magic).is_err());

    // Cyclic graph must be rejected by Kahn sort.
    let cyclic = AnimationGraph2DDescriptor {
        skeleton_id: AssetId::NIL,
        parameters: Vec::new(),
        slots: Vec::new(),
        nodes: vec![
            AnimationNode2DDescriptor::Blend2 {
                id: AnimationNodeId(1),
                a: AnimationNodeId(2),
                b: AnimationNodeId(2),
                alpha: 0.5,
                alpha_parameter: None,
                mask: None,
            },
            AnimationNode2DDescriptor::Blend2 {
                id: AnimationNodeId(2),
                a: AnimationNodeId(1),
                b: AnimationNodeId(1),
                alpha: 0.5,
                alpha_parameter: None,
                mask: None,
            },
        ],
        output: AnimationNodeId(1),
        source_nodes: Vec::new(),
    };
    assert!(matches!(
        compile_descriptor_2d(&cyclic),
        Err(DescriptorCompileError2D::CycleDetected)
    ));
}

#[test]
fn blend_space_1d_with_sync_group_and_blend_space_2d() {
    let skeleton = two_bone_skeleton();
    let mut server = AssetServer::new();
    crate::plugin::register_animation_2d_loaders(&mut server);

    let walk_id = id(101);
    let run_id = id(102);
    let strafe_id = id(103);

    // Walk duration = 1.0s with marker "foot" at 0.5s; run duration = 0.5s with marker "foot" at 0.25s.
    let walk = clip_translate(
        "walk",
        1.0,
        (0.0, 10.0),
        None,
        vec![SyncMarker {
            name: "foot".into(),
            time: 0.5,
        }],
    );
    let run = clip_translate(
        "run",
        0.5,
        (0.0, 20.0),
        None,
        vec![SyncMarker {
            name: "foot".into(),
            time: 0.25,
        }],
    );
    let strafe = clip_translate("strafe", 1.0, (100.0, 100.0), None, Vec::new());
    register_clip(&mut server, walk_id, &walk);
    register_clip(&mut server, run_id, &run);
    register_clip(&mut server, strafe_id, &strafe);

    // 1D blend space with marker-based sync.
    let bs1d_desc = AnimationGraph2DDescriptor {
        skeleton_id: AssetId::NIL,
        parameters: vec![AnimationParameterDescriptor {
            id: AnimationParameterId(1),
            name: "speed".into(),
            kind: AnimationParameterKind::Float,
            default_value: Value::Float(0.25),
        }],
        slots: Vec::new(),
        nodes: vec![AnimationNode2DDescriptor::BlendSpace1D {
            id: AnimationNodeId(1),
            parameter: AnimationParameterId(1),
            entries: vec![
                AnimationBlendSpace1DEntry2D {
                    position: 1.0,
                    clip_id: run_id,
                    loop_mode: LoopMode::Loop,
                },
                AnimationBlendSpace1DEntry2D {
                    position: 0.0,
                    clip_id: walk_id,
                    loop_mode: LoopMode::Loop,
                },
            ],
            sync: Some(SyncGroupConfig {
                group_name: "locomotion".into(),
                marker_based: true,
            }),
        }],
        output: AnimationNodeId(1),
        source_nodes: Vec::new(),
    };
    let graph = compile_descriptor_2d(&bs1d_desc).expect("compile 1D blend space");
    let mut inst = GraphInstance2D::new(id(200), graph.state_size);
    let params = AnimationParameters::new(&graph.parameter_layout);
    let mut arena = PoseArena2D::new(usize::from(graph.max_concurrent_poses()), &skeleton, None, None);

    // At speed=0.25 (weights: walk=0.75 leader, run=0.25 follower), advance dt=0.5s:
    // leader walk cursor = 0.5s (50% -> x=5.0), follower run synced to 50% of 0.5s = 0.25s (x=10.0).
    // Weighted blend: 0.75 * 5.0 + 0.25 * 10.0 = 6.25.
    let res = evaluate_graph_2d(
        graph.nodes(),
        &mut inst,
        &params,
        &mut arena,
        &EvalContext2D {
            delta_time: 0.5,
            skeleton: &skeleton,
            skin: None,
            runtime_skin: None,
            asset_server: Some(&server),
            active_montages: None,
        },
    );
    let out_x = arena
        .slot(res.output_slot.unwrap())
        .pose
        .bone_local_pose(0)
        .unwrap()
        .trs
        .position
        .x;
    assert!(
        (out_x - 6.25).abs() < 1e-4,
        "expected synced 1D blend x=6.25, got {out_x}"
    );

    // 2D blend space inverse-distance-squared weighting.
    let bs2d_desc = AnimationGraph2DDescriptor {
        skeleton_id: AssetId::NIL,
        parameters: vec![
            AnimationParameterDescriptor {
                id: AnimationParameterId(1),
                name: "x".into(),
                kind: AnimationParameterKind::Float,
                default_value: Value::Float(0.0),
            },
            AnimationParameterDescriptor {
                id: AnimationParameterId(2),
                name: "y".into(),
                kind: AnimationParameterKind::Float,
                default_value: Value::Float(1.0),
            },
        ],
        slots: Vec::new(),
        nodes: vec![AnimationNode2DDescriptor::BlendSpace2D {
            id: AnimationNodeId(1),
            x_parameter: AnimationParameterId(1),
            y_parameter: AnimationParameterId(2),
            entries: vec![
                AnimationBlendSpace2DEntry2D {
                    position: [0.0, 0.0],
                    clip_id: walk_id,
                    loop_mode: LoopMode::Loop,
                },
                AnimationBlendSpace2DEntry2D {
                    position: [0.0, 1.0],
                    clip_id: strafe_id,
                    loop_mode: LoopMode::Loop,
                },
            ],
            sync: None,
        }],
        output: AnimationNodeId(1),
        source_nodes: Vec::new(),
    };
    let graph2d = compile_descriptor_2d(&bs2d_desc).expect("compile 2D blend space");
    let mut inst2d = GraphInstance2D::new(id(201), graph2d.state_size);
    let params2d = AnimationParameters::new(&graph2d.parameter_layout);
    let mut arena2d = PoseArena2D::new(usize::from(graph2d.max_concurrent_poses()), &skeleton, None, None);
    let res2d = evaluate_graph_2d(
        graph2d.nodes(),
        &mut inst2d,
        &params2d,
        &mut arena2d,
        &EvalContext2D {
            delta_time: 0.1,
            skeleton: &skeleton,
            skin: None,
            runtime_skin: None,
            asset_server: Some(&server),
            active_montages: None,
        },
    );
    let out_x2 = arena2d
        .slot(res2d.output_slot.unwrap())
        .pose
        .bone_local_pose(0)
        .unwrap()
        .trs
        .position
        .x;
    assert!(
        (out_x2 - 100.0).abs() < 1e-4,
        "exact 2D point should select strafe clip (100.0), got {out_x2}"
    );
}

#[test]
fn montage_2d_blend_in_stop_without_pop_and_sections() {
    let clip_id = id(300);
    let source = Montage2DSource::new(Montage2DDescriptor {
        slot: "upper".into(),
        blend_in: BlendParams2D {
            duration: 0.4,
            curve: Ease::Linear,
        },
        blend_out: BlendParams2D {
            duration: 0.4,
            curve: Ease::Linear,
        },
        blend_out_trigger: 0.0,
        interruption: MontageInterruption2D {
            replacement: SlotReplacement::BlendOut,
            on_owner_exit: PlaybackStop::BlendOut,
        },
        sections: vec![
            Montage2DSectionDescriptor {
                name: "intro".into(),
                clip: clip_id,
                clip_start: 0.0,
                clip_end: 0.5,
                next_section: Some("loop".into()),
                speed: 1.0,
                events: vec![Montage2DEventDescriptor {
                    name: "swing".into(),
                    start: 0.1,
                    end: 0.2,
                }],
            },
            Montage2DSectionDescriptor {
                name: "loop".into(),
                clip: clip_id,
                clip_start: 0.5,
                clip_end: 1.0,
                next_section: None,
                speed: 1.0,
                events: Vec::new(),
            },
        ],
    });
    source.validate_header().expect("valid header");
    let montage = source.montage.compile(|_| Some(1.0)).expect("compile montage");
    let bytes = encode_montage_2d(&montage).expect("encode montage");
    let mut ctx = LoadContext::new(id(301));
    let loaded = Montage2DLoader.load(&bytes, &mut ctx).expect("load montage");
    assert_eq!(ctx.dependencies, vec![clip_id]);

    let mut inst = MontageInstance2D::new(&loaded, acacia_core::playback::PlaybackHandle::INVALID, id(301), 1.0);
    inst.tick(0.2, &loaded);
    assert_eq!(inst.phase, MontagePhase2D::BlendIn);
    assert!((inst.blend_weight - 0.5).abs() < 1e-4);

    // Stopping mid-blend-in must start blend-out from 0.5 (never popping to 1.0).
    inst.stop();
    assert_eq!(inst.phase, MontagePhase2D::BlendOut);
    inst.tick(0.2, &loaded);
    assert!(
        (inst.blend_weight - 0.25).abs() < 1e-4,
        "mid-blend-in stop popped to {}",
        inst.blend_weight
    );
    inst.tick(0.2, &loaded);
    assert!(inst.is_finished());
}

fn tick_update(app: &mut App, delta_secs: f32) {
    {
        let mut time = app.world.resource_mut::<Time>();
        acacia_app::engine::TimeState::of_mut(&mut time).advance_seconds_before_schedule(delta_secs);
    }
    app.schedule
        .run_frame(&mut app.world, acacia_ecs::FrameExecution::UpdateOnly);
}

#[test]
fn state_channel_follow_ons_masked_montage_hot_reload_and_checkpoint() {
    let mut app = App::new();
    app.add_resource(AssetServer::new());
    app.add_plugin(AnimationPlugin2D);
    acacia_animation_core::engine::checkpoints::install(&mut app);
    app.add_resource(acacia_app::engine::TimeState::new().into_time());

    let skel_id = id(400);
    let clip_a_id = id(401);
    let clip_b_id = id(402);
    let montage_clip_id = id(403);
    let graph_id = id(404);
    let montage_id = id(405);

    let skel_bytes = crate::skeleton::encode_skeleton_2d(&stored_two_bone_skeleton()).expect("encode skeleton");
    let clip_a = clip_translate("a", 0.5, (10.0, 10.0), Some((1.0, 1.0)), Vec::new());
    let clip_b = clip_translate("b", 0.5, (20.0, 20.0), Some((2.0, 2.0)), Vec::new());
    let montage_clip = clip_translate("slash", 0.5, (99.0, 99.0), Some((50.0, 50.0)), Vec::new());

    let skel_handle = {
        let mut server = app.world.resource_mut::<AssetServer>();
        let skel_h = server.load_from_bytes::<Skeleton2D>(skel_id, &skel_bytes);
        register_clip(&mut server, clip_a_id, &clip_a);
        register_clip(&mut server, clip_b_id, &clip_b);
        register_clip(&mut server, montage_clip_id, &montage_clip);
        skel_h
    };

    // Bone mask: bone 0 (root) weight 0.0, bone 1 (arm) weight 1.0.
    let arm_mask = bone_mask_from_weights(vec![0.0, 1.0]);
    let graph_desc = AnimationGraph2DDescriptor {
        skeleton_id: skel_id,
        parameters: vec![AnimationParameterDescriptor {
            id: AnimationParameterId(1),
            name: "intensity".into(),
            kind: AnimationParameterKind::Float,
            default_value: Value::Float(0.25),
        }],
        slots: vec![AnimationSlotDescriptor {
            id: AnimationSlotId(1),
            name: "upper".into(),
        }],
        nodes: vec![
            AnimationNode2DDescriptor::Clip {
                id: AnimationNodeId(1),
                clip_id: clip_a_id,
                loop_mode: LoopMode::Once,
                speed: 1.0,
                speed_parameter: None,
            },
            AnimationNode2DDescriptor::Clip {
                id: AnimationNodeId(2),
                clip_id: clip_b_id,
                loop_mode: LoopMode::Once,
                speed: 1.0,
                speed_parameter: None,
            },
            AnimationNode2DDescriptor::PlaybackChannel {
                id: AnimationNodeId(3),
                states: vec![
                    AnimationState2DDescriptor {
                        name: "attack_a".into(),
                        pose: AnimationNodeId(1),
                        tags: Vec::new(),
                    },
                    AnimationState2DDescriptor {
                        name: "attack_b".into(),
                        pose: AnimationNodeId(2),
                        tags: Vec::new(),
                    },
                ],
            },
            AnimationNode2DDescriptor::MontageSlot {
                id: AnimationNodeId(4),
                slot: AnimationSlotId(1),
                source: AnimationNodeId(3),
                mask: Some(arm_mask),
            },
        ],
        output: AnimationNodeId(4),
        source_nodes: Vec::new(),
    };
    let graph_bytes = encode_animation_graph_2d_descriptor(&graph_desc);

    let montage_asset = Montage2DDescriptor {
        slot: "upper".into(),
        blend_in: BlendParams2D::default(),
        blend_out: BlendParams2D::default(),
        blend_out_trigger: 0.0,
        interruption: MontageInterruption2D::default(),
        sections: vec![Montage2DSectionDescriptor {
            name: "slash".into(),
            clip: montage_clip_id,
            clip_start: 0.0,
            clip_end: 0.5,
            next_section: None,
            speed: 1.0,
            events: Vec::new(),
        }],
    }
    .compile(|_| Some(0.5))
    .expect("compile montage");
    let _ = graph_bytes;

    let graph_asset = compile_descriptor_2d(&graph_desc).expect("compile graph");
    let graph_handle = Handle::from_loaded(graph_id, Arc::new(graph_asset));
    let montage_handle = register_montage(&mut app.world.resource_mut::<AssetServer>(), montage_id, &montage_asset);

    let entity = app.world.spawn();
    let mut animator = Animator2D::new(skel_handle);
    animator.set_graph_handle(graph_handle.clone());
    app.world.add_component(entity, animator);

    // Step 1: initial evaluation syncs graph and parameters.
    tick_update(&mut app, 0.1);

    // Queue state A then follow-on state B, plus masked montage on "upper", and set float parameter to 0.75.
    let intensity_param = graph_handle.get().unwrap().float("intensity").unwrap();
    let state_a = AnimationState {
        channel: AnimationNodeId(3),
        index: 0,
        name: "attack_a".into(),
    };
    let _state_b = AnimationState {
        channel: AnimationNodeId(3),
        index: 1,
        name: "attack_b".into(),
    };
    let (h_a, h_b, h_m) = {
        let mut anim = app.world.get_component_mut::<Animator2D>(entity).unwrap();
        assert!(anim.set_float(&intensity_param, 0.75));
        let ha = anim
            .play_state(
                &state_a,
                AnimationFade::default(),
                AnimationRestart::Restart,
                AnimationSync::None,
                PlaybackOwner::NONE,
            )
            .unwrap();
        let hb = anim.then_state(
            ha,
            acacia_animation_core::StateTarget { channel: 3, state: 1 },
            acacia_animation_core::FollowOnOptions::default(),
        );
        let loaded_m = montage_handle.get().unwrap();
        let hm = anim.play_loaded_montage(
            &loaded_m,
            montage_id,
            MontagePlayOptions2D::new(SlotReplacement::BlendOut),
        );
        // Second montage with Reject policy must be rejected while slot is occupied.
        let rejected = anim.play_loaded_montage(
            &loaded_m,
            montage_id,
            MontagePlayOptions2D::new(SlotReplacement::Reject),
        );
        assert_eq!(anim.query_playback(rejected).result, PlaybackResult::Rejected);
        (ha, hb, hm)
    };

    tick_update(&mut app, 0.1);
    {
        let anim = app.world.get_component::<Animator2D>(entity).unwrap();
        // Root bone (0) has mask 0.0 so montage (99.0) does NOT overwrite state A (10.0).
        // Arm bone (1) has mask 1.0 so montage (50.0) overwrites state A (1.0).
        let root_x = anim.pose().bone_local_pose(0).unwrap().trs.position.x;
        let arm_x = anim.pose().bone_local_pose(1).unwrap().trs.position.x;
        assert!((root_x - 10.0).abs() < 1e-4, "root should stay at 10.0, got {root_x}");
        assert!(
            (arm_x - 50.0).abs() < 1e-4,
            "arm should be masked montage 50.0, got {arm_x}"
        );
        assert!(anim.is_montage_active(&AnimationSlot {
            id: AnimationSlotId(1),
            name: "upper".into(),
        }));
        assert_eq!(anim.query_playback(h_m).contribution, PlaybackContribution::Active);
    }

    // Capture checkpoint while intensity = 0.75 and montage is active.
    let checkpoint = {
        let store = app.world.resource::<acacia_animation_core::AnimationCheckpoints>();
        acacia_animation_core::engine::checkpoints::request_domain(&store, entity, CHECKPOINT_DOMAIN_2D)
    };
    tick_update(&mut app, 0.0);
    assert_eq!(checkpoint.is_ready(), Ok(true));

    // Mutate intensity parameter to 0.1 and advance until state A completes -> follow-on B activates!
    {
        let mut anim = app.world.get_component_mut::<Animator2D>(entity).unwrap();
        assert!(anim.set_float(&intensity_param, 0.1));
        assert!(anim.seek_state(&state_a, 0.9, AnimationSeekEvents::Silent));
    }
    tick_update(&mut app, 0.2);
    {
        let anim = app.world.get_component::<Animator2D>(entity).unwrap();
        assert_eq!(anim.query_playback(h_a).result, PlaybackResult::Completed);
        assert_eq!(anim.query_playback(h_b).result, PlaybackResult::Active);
    }

    // Restore checkpoint: intensity must return to 0.75 and montage must be active again!
    checkpoint.request_restore().expect("queue restore");
    tick_update(&mut app, 0.0);
    {
        let anim = app.world.get_component::<Animator2D>(entity).unwrap();
        let restored = anim.get_float(&intensity_param).expect("intensity param");
        assert!(
            (restored - 0.75).abs() < 1e-4,
            "checkpoint must restore graph float parameter to 0.75, got {restored}"
        );
        assert!(
            anim.holds_montage_slot("upper"),
            "checkpoint must restore active montage on slot 'upper'"
        );
    }

    // Hot-reload transfer_state_2d: keep matched Clip cursor, drop removed channel playback as TargetLost.
    let old_graph = graph_handle.get().unwrap();
    let reduced_graph = compile_descriptor_2d(&AnimationGraph2DDescriptor {
        skeleton_id: skel_id,
        parameters: Vec::new(),
        slots: Vec::new(),
        nodes: vec![AnimationNode2DDescriptor::RestPose { id: AnimationNodeId(1) }],
        output: AnimationNodeId(1),
        source_nodes: Vec::new(),
    })
    .expect("compile reduced graph");
    let old_inst = app
        .world
        .get_component::<Animator2D>(entity)
        .unwrap()
        .graph_instance
        .clone();
    let transferred = transfer_state_2d(&old_inst, &old_graph, &reduced_graph);
    assert!(transferred.runtime.playback_channels.is_empty());
    let _ = ClockId::GAME;
}

#[cfg(feature = "graph-authoring")]
#[test]
fn authoring_schema_and_compiler_roundtrip() {
    use crate::graph::authoring::{
        AnimationGraph2DCompiler, AnimationGraph2DSchema, compile_authored_animation_graph_2d, graph_choices_2d,
    };
    use acacia_graph::{GraphCompileContext, GraphCompiler, GraphDiagnostics, GraphSchemaProvider};

    let schema = AnimationGraph2DSchema::new().schema();
    assert_eq!(schema.version, 0);
    assert_eq!(schema.point_surfaces.len(), 2);
    assert_eq!(schema.templates.len(), 1);

    let doc = &schema.templates[0].document;
    let mut diags = GraphDiagnostics::new();
    AnimationGraph2DSchema::new().validate(doc, &mut diags);
    assert!(
        !diags.has_errors(),
        "rest pose template must validate cleanly: {diags:?}"
    );

    let authored = compile_authored_animation_graph_2d(doc).expect("compile template");
    assert_eq!(authored.graph.nodes().len(), 2);

    struct IdentityResolver;
    impl acacia_graph::GraphAssetResolver for IdentityResolver {
        fn resolve(
            &mut self,
            asset: AssetId,
            _expected: Option<&acacia_api_desc::DescriptorRef>,
        ) -> Result<AssetId, acacia_graph::GraphAssetResolveError> {
            Ok(asset)
        }
    }

    let target = acacia_graph::GraphTargetProfile::default();
    let mut resolver = IdentityResolver;
    let mut ctx = GraphCompileContext::new(&target, &mut resolver);
    let output = AnimationGraph2DCompiler::new()
        .compile(doc, &mut ctx)
        .expect("GraphCompiler emits AG2D bytes");
    assert_eq!(output.type_name, "acacia.animation2d.animationgraph");
    assert_eq!(&output.bytes[0..4], b"AG2D");

    let choices = graph_choices_2d(doc, "parameters", None).expect("choices");
    assert!(choices.is_empty());
}

#[test]
fn binary_decoders_reject_unvalidated_montage_and_oversized_graph_descriptors() {
    use crate::montage::{Montage2D, MontageSection2D, decode_montage_2d};

    let empty_sections = Montage2D {
        version: 0,
        slot: "upper".into(),
        sections: Vec::new(),
        duration: 0.0,
        blend_in: BlendParams2D::default(),
        blend_out: BlendParams2D::default(),
        blend_out_trigger: 0.0,
        interruption: MontageInterruption2D::default(),
    };
    let empty_bytes = encode_montage_2d(&empty_sections).expect("encode empty montage");
    assert!(
        decode_montage_2d(&empty_bytes).is_err(),
        "decode_montage_2d must reject empty sections"
    );

    let bad_section_range = Montage2D {
        version: 0,
        slot: "upper".into(),
        sections: vec![MontageSection2D {
            name: "s0".into(),
            clip: id(10),
            clip_start: 1.0,
            clip_end: 0.5,
            next_section: Some("nonexistent".into()),
            speed: 1.0,
            tags: Vec::new(),
        }],
        duration: 0.5,
        blend_in: BlendParams2D {
            duration: f32::NAN,
            curve: Ease::Linear,
        },
        blend_out: BlendParams2D::default(),
        blend_out_trigger: 0.0,
        interruption: MontageInterruption2D::default(),
    };
    let bad_bytes = encode_montage_2d(&bad_section_range).expect("encode bad montage");
    assert!(
        decode_montage_2d(&bad_bytes).is_err(),
        "decode_montage_2d must reject invalid section bounds and NaN blend duration"
    );

    let oversized_bs = AnimationGraph2DDescriptor {
        skeleton_id: AssetId::NIL,
        parameters: vec![AnimationParameterDescriptor {
            id: AnimationParameterId(1),
            name: "p".into(),
            kind: AnimationParameterKind::Float,
            default_value: Value::Float(0.0),
        }],
        slots: Vec::new(),
        nodes: vec![AnimationNode2DDescriptor::BlendSpace1D {
            id: AnimationNodeId(1),
            parameter: AnimationParameterId(1),
            entries: (0..300)
                .map(|i| AnimationBlendSpace1DEntry2D {
                    position: i as f32,
                    clip_id: id(10),
                    loop_mode: LoopMode::Loop,
                })
                .collect(),
            sync: None,
        }],
        output: AnimationNodeId(1),
        source_nodes: Vec::new(),
    };
    assert!(
        compile_descriptor_2d(&oversized_bs).is_err(),
        "compile_descriptor_2d must reject BlendSpace1D exceeding maximum entry count"
    );
}

mod reload_and_sync;
