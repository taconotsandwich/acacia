//! Deterministic instruction-counted benchmarks for 2D skeletal pose solving,
//! multi-track mixing, weighted + FFD mesh deformation, concave earcut
//! clipping, and `Animator2D` blend-space + montage graph evaluation.

use acacia_core::engine::ToScript;
use std::hint::black_box;
use std::sync::Arc;

use acacia_animation_core::engine::bone_mask_from_weights;
use acacia_animation_core::{
    AnimationFade, AnimationNodeId, AnimationParameterDescriptor, AnimationParameterId, AnimationParameterKind,
    AnimationParameterName, AnimationSlotDescriptor, AnimationSlotId, LoopMode, SlotReplacement, SyncGroupConfig,
};
use acacia_animation2d::AnimationPlugin2D;
use acacia_animation2d::engine::{
    animator_2d_new, animator_2d_play_montage, animator_2d_set_graph_handle, apply_animator_2d_set_float,
    clip_2d_from_stored, skeleton_from_stored,
};
use acacia_animation2d::graph::descriptor::{
    AnimationBlendSpace1DEntry2D, AnimationGraph2DDescriptor, AnimationNode2DDescriptor, compile_descriptor_2d,
};
use acacia_animation2d::montage::{
    BlendParams2D, Montage2D, Montage2DDescriptor, Montage2DSectionDescriptor, MontageInterruption2D,
    MontagePlayOptions2D, encode_montage_2d,
};
use acacia_animation2d::skeletal_animator::Animator2D;
use acacia_animation2d::skeleton::{
    Attachment2D, BoneData2D, BoneInheritMode, BonePose2D, IKConstraintData2D, MeshAttachment2D,
    PhysicsConstraintData2D, SKELETON2D_FORMAT_VERSION, Skeleton2D, SkeletonClipper2D, SkeletonConstraintContext2D,
    SkeletonConstraintState2D, SkeletonPose2D, SlotBlendMode, SlotData2D, StoredSkeleton2D, StoredSkin2D,
    StoredSkinEntry2D, TransformConstraintData2D, VertexVertices2D, evaluate_pose_with_constraints,
};
use acacia_animation2d::tracks::{
    ANIMATION_CLIP_2D_FORMAT_VERSION, AnimationClip2D, Curve2D, CurveSegment2D, DeformKey2D, DeformState2D,
    DeformTimeline2D, Keyframe2D, StoredAnimationClip2D, Timeline2D, TrackMixBlend, TrackMixer2D,
    TrackMixerApplyContext2D, TrackPlayOptions2D, encode_animation_clip_2d,
};
use acacia_app::{App, Time};
use acacia_benchmark_support::{Instructions, criterion_case, instruction_group};
use acacia_core::{Asset, AssetId, Color, NodePose2D, SkinInfluence, SkinInfluences, Vector2};
use acacia_ecs::FrameExecution;
use acacia_loader::{AssetServer, Handle, TomlCatalog};
use acacia_value::Value;
use criterion::{Criterion, criterion_main};
use glam::Vec2;

fn add_catalog_entry(server: &mut AssetServer, asset_id: AssetId, type_name: &str) {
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
    server.add_catalog(TomlCatalog::from_toml(&toml).expect("valid bench catalog"));
}

fn build_rig(bone_count: usize) -> Skeleton2D {
    assert!(bone_count >= 16);
    let mut bones = Vec::with_capacity(bone_count);
    bones.push(BoneData2D {
        name: "root".into(),
        parent: None,
        length: 0.0,
        setup: BonePose2D::IDENTITY,
        inherit: BoneInheritMode::Normal,
        skin_required: false,
    });
    for i in 1..bone_count {
        let parent = if i <= 4 {
            (i - 1) as u16
        } else if i <= 20 {
            match (i - 5) % 4 {
                0 => 2,
                1 => (i - 1) as u16,
                2 => 0,
                _ => (i - 2) as u16,
            }
        } else if (i - 21) % 4 == 0 {
            2
        } else {
            (i - 1) as u16
        };
        let angle = (i as f32) * 0.07;
        bones.push(BoneData2D {
            name: format!("b{i}"),
            parent: Some(parent),
            length: 12.0,
            setup: BonePose2D::new(
                NodePose2D {
                    position: Vector2::new(12.0, (i % 3) as f32 - 1.0),
                    rotation: angle,
                    scale: Vector2::ONE,
                },
                Vector2::ZERO,
            ),
            inherit: BoneInheritMode::Normal,
            skin_required: false,
        });
    }

    let slots = (0..8u16)
        .map(|s| SlotData2D {
            name: format!("slot_{s}"),
            bone: (s * 2).min((bone_count - 1) as u16),
            attachment: Some(format!("mesh_{s}")),
            color: Color::WHITE,
            dark_color: None,
            blend_mode: SlotBlendMode::Normal,
        })
        .collect();

    let entries = (0..8u16)
        .map(|s| StoredSkinEntry2D {
            slot: s,
            name: format!("mesh_{s}"),
            attachment: Attachment2D::Mesh(MeshAttachment2D {
                sprite: AssetId::new(),
                uvs: vec![
                    Vector2::ZERO,
                    Vector2::UNIT_X,
                    Vector2::ONE,
                    Vector2::UNIT_Y,
                    Vector2::new(0.5, 0.0),
                    Vector2::new(0.5, 1.0),
                ],
                vertices: VertexVertices2D::Local(vec![
                    Vector2::new(-8.0, -8.0),
                    Vector2::new(8.0, -8.0),
                    Vector2::new(8.0, 8.0),
                    Vector2::new(-8.0, 8.0),
                    Vector2::new(0.0, -8.0),
                    Vector2::new(0.0, 8.0),
                ]),
                indices: vec![0, 4, 5, 0, 5, 3, 4, 1, 2, 4, 2, 5],
                hull_vertex_count: 4,
                color: Color::WHITE,
                parent_mesh: None,
                deform_inherit: false,
                sequence_frames: Vec::new(),
            }),
        })
        .collect();

    let mut ik_constraints = Vec::new();
    let mut order = 0u32;
    for limb in 0..4u16 {
        let upper = 5 + limb * 4;
        let lower = upper + 1;
        let target = upper + 2;
        if usize::from(target) < bone_count {
            ik_constraints.push(IKConstraintData2D {
                name: format!("ik_{limb}"),
                order,
                skin_required: false,
                bones: vec![upper, lower],
                target,
                bend_direction: 1,
                compress: false,
                stretch: false,
                uniform: false,
                softness: 0.5,
                mix: 0.85,
            });
            order += 1;
        }
    }

    let mut transform_constraints = Vec::new();
    if bone_count >= 28 {
        for t in 0..2u16 {
            transform_constraints.push(TransformConstraintData2D {
                name: format!("tc_{t}"),
                order,
                skin_required: false,
                bones: vec![21 + t * 4],
                target: 3 + t,
                offset: BonePose2D::IDENTITY,
                local: false,
                relative: true,
                mix_rotate: 0.6,
                mix_x: 0.5,
                mix_y: 0.5,
                mix_scale_x: 0.0,
                mix_scale_y: 0.0,
                mix_shear_y: 0.0,
            });
            order += 1;
        }
    }

    let mut physics_constraints = Vec::new();
    for p in 0..4u16 {
        let b = (bone_count as u16).saturating_sub(1 + p);
        if b > 0 {
            physics_constraints.push(PhysicsConstraintData2D {
                name: format!("phys_{p}"),
                order,
                skin_required: false,
                bone: b,
                inertia: 0.6,
                strength: 120.0,
                damping: 0.85,
                mass_inverse: 1.0,
                wind: 4.0,
                gravity: -40.0,
                mix: 0.75,
                limit: 500.0,
                x: 0.0,
                y: 0.0,
                rotate: 0.8,
                scale_x: 0.0,
                shear_x: 0.0,
                tx_global: false,
                ty_global: false,
                rotate_global: false,
                scale_x_global: false,
                shear_x_global: false,
                wind_global: false,
                gravity_global: false,
                mix_global: false,
            });
            order += 1;
        }
    }

    skeleton_from_stored(StoredSkeleton2D {
        version: SKELETON2D_FORMAT_VERSION,
        name: format!("rig_{bone_count}"),
        bones,
        slots,
        default_skin: StoredSkin2D {
            version: SKELETON2D_FORMAT_VERSION,
            name: "default".into(),
            skeleton: AssetId::NIL,
            bones: Vec::new(),
            ik_constraints: Vec::new(),
            transform_constraints: Vec::new(),
            path_constraints: Vec::new(),
            physics_constraints: Vec::new(),
            entries,
        },
        ik_constraints,
        transform_constraints,
        path_constraints: Vec::new(),
        physics_constraints,
        named_skins: Vec::new(),
        named_clips: Vec::new(),
    })
    .expect("valid benchmark Skeleton2D")
}

fn build_stored_clip(
    name: &str,
    bone_range: std::ops::Range<u16>,
    phase: f32,
    with_deform: bool,
) -> StoredAnimationClip2D {
    let mut timelines = Vec::new();
    for bone in bone_range {
        let base = phase + (bone as f32) * 0.05;
        timelines.push(Timeline2D::BoneRotate {
            bone,
            curve: Curve2D::new(vec![
                Keyframe2D {
                    time: 0.0,
                    values: [base],
                    curve: CurveSegment2D::Bezier([[0.2, base + 0.15, 0.4, base + 0.35]]),
                },
                Keyframe2D {
                    time: 0.5,
                    values: [base + 0.4],
                    curve: CurveSegment2D::Linear,
                },
                Keyframe2D {
                    time: 1.0,
                    values: [base],
                    curve: CurveSegment2D::Linear,
                },
            ])
            .expect("valid rotate curve"),
        });
        timelines.push(Timeline2D::BoneTranslate {
            bone,
            curve: Curve2D::new(vec![
                Keyframe2D {
                    time: 0.0,
                    values: [0.0, 0.0],
                    curve: CurveSegment2D::Linear,
                },
                Keyframe2D {
                    time: 0.5,
                    values: [1.5 + phase, -0.75],
                    curve: CurveSegment2D::Linear,
                },
                Keyframe2D {
                    time: 1.0,
                    values: [0.0, 0.0],
                    curve: CurveSegment2D::Linear,
                },
            ])
            .expect("valid translate curve"),
        });
    }
    if with_deform {
        timelines.push(Timeline2D::Deform(DeformTimeline2D {
            slot: 0,
            skin: None,
            attachment: "mesh_0".into(),
            vertex_count: 6,
            keys: vec![
                DeformKey2D {
                    time: 0.0,
                    offset: 0,
                    deltas: vec![Vec2::new(0.5, -0.25), Vec2::new(-0.5, 0.25)],
                    curve: CurveSegment2D::Linear,
                },
                DeformKey2D {
                    time: 1.0,
                    offset: 0,
                    deltas: vec![Vec2::new(1.5, -0.75), Vec2::new(-1.5, 0.75)],
                    curve: CurveSegment2D::Linear,
                },
            ],
        }));
    }
    StoredAnimationClip2D {
        version: ANIMATION_CLIP_2D_FORMAT_VERSION,
        name: name.into(),
        skeleton: AssetId::NIL,
        duration: 1.0,
        timelines,
        tags: Vec::new(),
        sync_markers: Vec::new(),
    }
}

struct GraphEvalWorkload {
    app: App,
}

impl GraphEvalWorkload {
    fn new() -> Self {
        let mut app = App::new();
        app.add_resource(AssetServer::new());
        app.add_resource(acacia_app::engine::TimeState::new().into_time());
        app.add_plugin(AnimationPlugin2D);

        let skeleton = Arc::new(build_rig(32));
        let skel_id = AssetId::new();
        let skel_handle = Handle::from_loaded(skel_id, Arc::clone(&skeleton));

        let idle_id = AssetId::new();
        let walk_id = AssetId::new();
        let run_id = AssetId::new();
        let upper_a_id = AssetId::new();
        let upper_b_id = AssetId::new();
        let montage_id = AssetId::new();
        let graph_id = AssetId::new();

        let montage_desc = Montage2DDescriptor {
            slot: "UpperBody".into(),
            blend_in: BlendParams2D::default(),
            blend_out: BlendParams2D::default(),
            blend_out_trigger: 0.0,
            interruption: MontageInterruption2D::default(),
            sections: vec![
                Montage2DSectionDescriptor {
                    name: "SwingA".into(),
                    clip: upper_a_id,
                    clip_start: 0.0,
                    clip_end: 1.0,
                    next_section: Some("SwingB".into()),
                    speed: 1.0,
                    events: Vec::new(),
                },
                Montage2DSectionDescriptor {
                    name: "SwingB".into(),
                    clip: upper_b_id,
                    clip_start: 0.0,
                    clip_end: 1.0,
                    next_section: Some("SwingA".into()),
                    speed: 1.0,
                    events: Vec::new(),
                },
            ],
        };
        let compiled_montage = montage_desc.compile(|_| Some(1.0)).expect("compile cyclic montage");

        let montage_handle = {
            let mut server = app.world.resource_mut::<AssetServer>();
            for (cid, name, range, ph, def) in [
                (idle_id, "idle", 0..32u16, 0.0, true),
                (walk_id, "walk", 0..32u16, 0.3, true),
                (run_id, "run", 0..32u16, 0.7, true),
                (upper_a_id, "upper_a", 12..32u16, 1.1, false),
                (upper_b_id, "upper_b", 12..32u16, 1.5, false),
            ] {
                add_catalog_entry(&mut server, cid, AnimationClip2D::TYPE_NAME);
                let bytes = encode_animation_clip_2d(&build_stored_clip(name, range, ph, def)).unwrap();
                let _ = server.load_from_bytes::<AnimationClip2D>(cid, &bytes);
                server.process_dependencies();
            }
            add_catalog_entry(&mut server, montage_id, Montage2D::TYPE_NAME);
            let mbytes = encode_montage_2d(&compiled_montage).unwrap();
            let mh = server.load_from_bytes::<Montage2D>(montage_id, &mbytes);
            server.process_dependencies();
            mh
        };

        let mut upper_weights = vec![0.0_f32; 32];
        for w in &mut upper_weights[12..] {
            *w = 1.0;
        }
        let upper_mask = bone_mask_from_weights(upper_weights);

        let graph_desc = AnimationGraph2DDescriptor {
            skeleton_id: skel_id,
            parameters: vec![AnimationParameterDescriptor {
                id: AnimationParameterId(1),
                name: "speed".into(),
                kind: AnimationParameterKind::Float,
                default_value: Value::from_f32(0.65),
            }],
            slots: vec![AnimationSlotDescriptor {
                id: AnimationSlotId(1),
                name: "UpperBody".into(),
            }],
            nodes: vec![
                AnimationNode2DDescriptor::BlendSpace1D {
                    id: AnimationNodeId(1),
                    parameter: AnimationParameterId(1),
                    entries: vec![
                        AnimationBlendSpace1DEntry2D {
                            position: 0.0,
                            clip_id: idle_id,
                            loop_mode: LoopMode::Loop,
                        },
                        AnimationBlendSpace1DEntry2D {
                            position: 0.5,
                            clip_id: walk_id,
                            loop_mode: LoopMode::Loop,
                        },
                        AnimationBlendSpace1DEntry2D {
                            position: 1.0,
                            clip_id: run_id,
                            loop_mode: LoopMode::Loop,
                        },
                    ],
                    sync: Some(SyncGroupConfig {
                        group_name: "locomotion".into(),
                        marker_based: false,
                    }),
                },
                AnimationNode2DDescriptor::MontageSlot {
                    id: AnimationNodeId(2),
                    slot: AnimationSlotId(1),
                    source: AnimationNodeId(1),
                    mask: Some(upper_mask),
                },
            ],
            output: AnimationNodeId(2),
            source_nodes: Vec::new(),
        };
        let graph = Arc::new(compile_descriptor_2d(&graph_desc).expect("compile benchmark graph"));

        let entity = app.world.spawn();
        let mut anim = animator_2d_new(skel_handle);
        animator_2d_set_graph_handle(&mut anim, Handle::from_loaded(graph_id, Arc::clone(&graph)));
        let loaded_montage = montage_handle.get().expect("loaded montage");
        let _ = animator_2d_play_montage(
            &mut anim,
            &loaded_montage,
            montage_id,
            MontagePlayOptions2D::new(SlotReplacement::BlendOut),
        );
        app.world.add_component(entity, anim);

        // Warm two frames so graph sync, parameter value, and handles settle before measurement.
        let mut workload = Self { app };
        workload.step();
        {
            let mut anim_mut = workload
                .app
                .world
                .get_component_mut::<Animator2D>(entity)
                .expect("Animator2D component");
            apply_animator_2d_set_float(&mut anim_mut, (AnimationParameterName::new("speed"), 0.65));
        }
        workload.step();
        workload
    }

    fn step(&mut self) {
        {
            let mut time = self.app.world.resource_mut::<Time>();
            acacia_app::engine::TimeState::of_mut(&mut time).advance_seconds_before_schedule(1.0 / 60.0);
        }
        self.app
            .schedule
            .run_frame(&mut self.app.world, FrameExecution::UpdateOnly);
    }
}

fn skeletal_eval(c: &mut Criterion<Instructions>) {
    let mut group = c.benchmark_group("animation2d.skeletal");

    // 1. 64-bone pose + IK + Transform + Physics constraint evaluation.
    {
        let skeleton = build_rig(64);
        let mut pose = SkeletonPose2D::new(&skeleton);
        pose.refresh_skin_activity(&skeleton, None, None);
        let mut constraint_state = SkeletonConstraintState2D::new(&skeleton);
        let mut tick = 0u32;
        criterion_case!(group, "animation2d.skeletal.pose-eval.64-bones", |b| {
            b.iter(|| {
                tick = tick.wrapping_add(1);
                let phase = (tick & 63) as f32 * 0.01;
                pose.reset_to_setup_pose(&skeleton);
                pose.local_poses_mut()[1].trs.rotation += phase;
                let ctx = SkeletonConstraintContext2D {
                    skin: None,
                    runtime_skin: None,
                    delta_seconds: 1.0 / 60.0,
                    ffd_lookup: None,
                };
                evaluate_pose_with_constraints(black_box(&skeleton), &mut pose, &mut constraint_state, &ctx);
                black_box(pose.bone_world_affine(63));
            });
        });
    }

    // 2. 4-track TrackMixer2D blending (Replace, masked First, Add, crossfaded deform overlay).
    {
        let skeleton = build_rig(32);
        let mut pose = SkeletonPose2D::new(&skeleton);
        let mut deform = DeformState2D::new();
        let mut constraints = SkeletonConstraintState2D::new(&skeleton);
        let c0_id = AssetId::new();
        let c1_id = AssetId::new();
        let c2_id = AssetId::new();
        let c3_id = AssetId::new();
        let c0 = clip_2d_from_stored(build_stored_clip("loco", 0..32, 0.0, true)).unwrap();
        let c1 = clip_2d_from_stored(build_stored_clip("aim", 12..32, 0.4, false)).unwrap();
        let c2 = clip_2d_from_stored(build_stored_clip("add", 1..16, 0.2, false)).unwrap();
        let c3 = clip_2d_from_stored(build_stored_clip("overlay", 20..32, 0.8, true)).unwrap();

        let mut upper = vec![0.0_f32; 32];
        for w in &mut upper[12..] {
            *w = 1.0;
        }
        let upper_mask = bone_mask_from_weights(upper);

        let mut mixer = TrackMixer2D::new();
        mixer
            .set_animation(
                0,
                c0_id,
                TrackPlayOptions2D {
                    loop_mode: LoopMode::Loop,
                    mix_blend: TrackMixBlend::Replace,
                    ..TrackPlayOptions2D::default()
                },
            )
            .unwrap();
        mixer
            .set_animation(
                1,
                c1_id,
                TrackPlayOptions2D {
                    loop_mode: LoopMode::Loop,
                    mix_blend: TrackMixBlend::First,
                    alpha: 0.85,
                    bone_mask: Some(upper_mask),
                    ..TrackPlayOptions2D::default()
                },
            )
            .unwrap();
        mixer
            .set_animation(
                2,
                c2_id,
                TrackPlayOptions2D {
                    loop_mode: LoopMode::Loop,
                    mix_blend: TrackMixBlend::Add,
                    alpha: 0.5,
                    ..TrackPlayOptions2D::default()
                },
            )
            .unwrap();
        mixer
            .set_animation(
                3,
                c3_id,
                TrackPlayOptions2D {
                    loop_mode: LoopMode::Loop,
                    mix_blend: TrackMixBlend::Replace,
                    alpha: 0.7,
                    fade: Some(AnimationFade {
                        seconds: 100.0,
                        ..AnimationFade::default()
                    }),
                    ..TrackPlayOptions2D::default()
                },
            )
            .unwrap();

        criterion_case!(group, "animation2d.skeletal.track-mix.4-tracks", |b| {
            b.iter(|| {
                let ctx = TrackMixerApplyContext2D {
                    skin: None,
                    runtime_skin: None,
                    delta_seconds: 1.0 / 60.0,
                };
                let tags = mixer.step_without_constraints(
                    black_box(&skeleton),
                    &mut pose,
                    &mut deform,
                    &mut constraints,
                    &ctx,
                    |id| {
                        if id == c0_id {
                            Some(&c0)
                        } else if id == c1_id {
                            Some(&c1)
                        } else if id == c2_id {
                            Some(&c2)
                        } else if id == c3_id {
                            Some(&c3)
                        } else {
                            None
                        }
                    },
                );
                let c_ctx = SkeletonConstraintContext2D {
                    skin: None,
                    runtime_skin: None,
                    delta_seconds: 1.0 / 60.0,
                    ffd_lookup: None,
                };
                evaluate_pose_with_constraints(&skeleton, &mut pose, &mut constraints, &c_ctx);
                black_box((tags.len(), pose.bone_world_affine(31)));
            });
        });
    }

    // 3. 256-vertex weighted skinned + FFD mesh deformation (4 bone influences/vertex).
    {
        let skeleton = build_rig(32);
        let mut pose = SkeletonPose2D::new(&skeleton);
        pose.refresh_skin_activity(&skeleton, None, None);
        let mut cstate = SkeletonConstraintState2D::new(&skeleton);
        evaluate_pose_with_constraints(
            &skeleton,
            &mut pose,
            &mut cstate,
            &SkeletonConstraintContext2D::default(),
        );

        let counts = vec![4u8; 256];
        let mut raw_inf = Vec::with_capacity(256 * 4);
        let mut bind_positions = Vec::with_capacity(256 * 4);
        for v in 0..256u16 {
            let b0 = v % 28;
            for (k, w) in [(0u16, 0.45_f32), (1, 0.30), (2, 0.15), (3, 0.10)] {
                raw_inf.push(SkinInfluence {
                    joint: b0 + k,
                    weight: w,
                });
                bind_positions.push(Vec2::new((v % 16) as f32 * 4.0, (v / 16) as f32 * 4.0));
            }
        }
        let influences = SkinInfluences::new(counts, raw_inf).expect("valid influences");
        let vertices = VertexVertices2D::Weighted {
            influences,
            bind_positions: bind_positions.to_script(),
        };
        let ffd_offsets = vec![Vec2::new(0.35, -0.25); 256 * 4];
        let mut out = Vec::with_capacity(256);

        criterion_case!(group, "animation2d.skeletal.mesh-deform.256-verts", |b| {
            b.iter(|| {
                let ok = pose.deform_vertices(0, black_box(&vertices), black_box(Some(&ffd_offsets)), &mut out);
                black_box((ok, out.len()));
            });
        });
    }

    // 4. Concave polygon earcut + Sutherland-Hodgman triangle clipping.
    {
        let concave_clip = [
            Vec2::new(0.0, 0.0),
            Vec2::new(80.0, 0.0),
            Vec2::new(80.0, 80.0),
            Vec2::new(52.0, 80.0),
            Vec2::new(52.0, 32.0),
            Vec2::new(28.0, 32.0),
            Vec2::new(28.0, 80.0),
            Vec2::new(0.0, 80.0),
        ];
        let mut positions = Vec::new();
        let mut uvs = Vec::new();
        for gy in 0..=8 {
            for gx in 0..=8 {
                positions.push(Vec2::new(gx as f32 * 10.0, gy as f32 * 10.0));
                uvs.push(Vec2::new(gx as f32 / 8.0, gy as f32 / 8.0));
            }
        }
        let mut indices = Vec::new();
        for gy in 0..8u16 {
            for gx in 0..8u16 {
                let i0 = gy * 9 + gx;
                let i1 = i0 + 1;
                let i2 = i0 + 9;
                let i3 = i2 + 1;
                indices.extend_from_slice(&[i0, i1, i3, i0, i3, i2]);
            }
        }
        let mut clipper = SkeletonClipper2D::new();
        let mut out_pos = Vec::new();
        let mut out_uv = Vec::new();
        let mut out_idx = Vec::new();

        criterion_case!(group, "animation2d.skeletal.clipping.earcut", |b| {
            b.iter(|| {
                let started = clipper.begin_clip(black_box(&concave_clip), None);
                clipper.clip_triangles(
                    black_box(&positions),
                    black_box(&uvs),
                    black_box(&indices),
                    &mut out_pos,
                    &mut out_uv,
                    &mut out_idx,
                );
                clipper.end_clip();
                black_box((started, out_idx.len()));
            });
        });
    }

    // 5. Animator2D graph evaluation with a 1D blend space (sync group) + masked MontageSlot.
    {
        let mut workload = GraphEvalWorkload::new();
        criterion_case!(group, "animation2d.skeletal.graph-eval.blend-montage", |b| {
            b.iter(|| {
                workload.step();
            });
        });
    }

    group.finish();
}

instruction_group!(benches, skeletal_eval);
criterion_main!(benches);
