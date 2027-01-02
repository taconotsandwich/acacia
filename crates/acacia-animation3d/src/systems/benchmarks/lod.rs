use acacia_core::engine::EntityBits;
use acacia_core::engine::ToGlam;
use std::hint::black_box;
use std::sync::Arc;

use acacia_core::{AssetId, Entity, Matrix4x4, Quaternion, Vector3};
use acacia_curve::{Curve, CurveInterpolation, CurveKey};
use acacia_loader::AssetServer;

use crate::clip::{AnimationClip3D, BoneTrack};
use crate::components::{Animator3D, PoseOutput};
use crate::graph::node::{AnimationGraph3D, GraphNode};
use crate::skeleton::{BoneLodLevel, BoneTransform, Skeleton3D};
use crate::skinning::SkinningData;
use acacia_animation_core::engine::{animation_parameters_floats_mut, parameter_layout_float_names_mut};
use acacia_animation_core::{LoopMode, ParameterLayout};

use super::super::evaluation::{
    AnimationEvalOptions, AnimationEvalTargets, AnimationRuntimeInputs, evaluate_single_entity_with_runtime,
};
use super::super::evaluation_cache::AnimationEntityEvaluationScratch;
use super::super::lod::{AnimationBindingCache, AnimationBindingSource};

pub(in crate::systems) fn graph(id: AssetId, clip: AssetId) -> AnimationGraph3D {
    AnimationGraph3D {
        skeleton_id: id,
        nodes: vec![
            GraphNode::SampleClip {
                clip: clip.into(),
                cursor_offset: 0,
                speed_param: None,
                out: 0,
            },
            GraphNode::Output { input: 0 },
        ],
        parameter_layout: ParameterLayout::default(),
        clip_references: vec![clip],
        max_concurrent_poses: 4,
        state_size: 4,
        state_metadata: Vec::new(),
    }
}

pub(in crate::systems) fn server(skeleton: &Skeleton3D, id: AssetId) -> AssetServer {
    let mut server = AssetServer::new();
    server.register_loader(crate::skeleton::Skeleton3DLoader);
    server.register_loader(crate::clip::AnimationClip3DLoader);
    server.register_loader(crate::clip::streaming::ClipSegmentLoader);
    super::assets::load(&mut server, id, skeleton);
    server
}

struct Character {
    animator: Animator3D,
    scratch: AnimationEntityEvaluationScratch,
    pose: PoseOutput,
    skinning: SkinningData,
}

pub(in crate::systems) fn workload(bones: u16) -> (Skeleton3D, AnimationGraph3D, AssetServer) {
    keyed_workload(bones, 2)
}

/// The workload with `keys` evenly spaced keys on each curve of its two-second clips.
fn keyed_workload(bones: u16, keys: u16) -> (Skeleton3D, AnimationGraph3D, AssetServer) {
    let times = || (0..keys).map(|key| f32::from(key) * 2.0 / f32::from(keys - 1));
    let id = AssetId::new();
    let mut skeleton = Skeleton3D::new(
        (0..bones).map(|bone| format!("bone_{bone}")).collect(),
        (0..bones)
            .map(|bone| if bone == 0 { -1 } else { ((bone - 1) / 4) as i16 })
            .collect(),
        vec![BoneTransform::IDENTITY; bones as usize],
        vec![Matrix4x4::IDENTITY.to_glam(); bones as usize],
    );
    skeleton.bone_lods = [bones / 4, bones / 16]
        .map(|count| BoneLodLevel {
            required_bones: (0..count).collect(),
        })
        .to_vec();
    let mut server = server(&skeleton, id);
    let mut clips = Vec::new();
    for direction in [1.0, -1.0] {
        let mut clip = AnimationClip3D::new(id, 2.0, 30.0);
        clip.loop_mode = LoopMode::Loop;
        for bone in 0..bones {
            clip.tracks.resident_mut().unwrap().bones.push(BoneTrack {
                bone_index: bone,
                translations: Curve::new(
                    times()
                        .map(|time| CurveKey::new(time, Vector3::UNIT_Y * (bone as f32 * 0.001 + time * direction)))
                        .collect(),
                    CurveInterpolation::Linear,
                )
                .unwrap(),
                rotations: Curve::new(
                    times()
                        .map(|time| {
                            CurveKey::new(
                                time,
                                Quaternion::create_from_axis_angle(Vector3::UNIT_Y, time * direction * 0.1),
                            )
                        })
                        .collect(),
                    CurveInterpolation::Linear,
                )
                .unwrap(),
                scales: Curve::new(Vec::new(), CurveInterpolation::Linear).unwrap(),
            });
        }
        clips.push(super::assets::load(&mut server, AssetId::new(), &clip).id());
    }
    let mut graph = graph(id, clips[0]);
    parameter_layout_float_names_mut(&mut graph.parameter_layout).insert("blend".into(), 0);
    graph.nodes = vec![
        GraphNode::SampleClip {
            clip: clips[0].into(),
            cursor_offset: 0,
            speed_param: None,
            out: 0,
        },
        GraphNode::SampleClip {
            clip: clips[1].into(),
            cursor_offset: 4,
            speed_param: None,
            out: 1,
        },
        GraphNode::Blend {
            a: 0,
            b: 1,
            alpha_param: 0,
            out: 2,
        },
        GraphNode::Output { input: 2 },
    ];
    graph.state_size = 8;
    graph.clip_references = clips;
    (skeleton, graph, server)
}

fn characters(skeleton: &Skeleton3D, graph: &AnimationGraph3D, count: usize, lod: u8) -> Vec<Character> {
    (0..count)
        .map(|index| {
            let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &graph.parameter_layout);
            animator.lod_level = lod;
            animator.speed = 0.5 + index as f32 / count as f32;
            animation_parameters_floats_mut(&mut animator.parameters)[0] = index as f32 / count as f32;
            Character {
                animator,
                scratch: AnimationEntityEvaluationScratch::default(),
                pose: PoseOutput::new(skeleton.bone_count),
                skinning: SkinningData { matrices: Vec::new() },
            }
        })
        .collect()
}

fn frame(
    characters: &mut [Character],
    skeleton: &Arc<Skeleton3D>,
    graph: &Arc<AnimationGraph3D>,
    server: &AssetServer,
    mut bindings: Option<&mut AnimationBindingCache>,
) {
    for (index, character) in characters.iter_mut().enumerate() {
        if let Some(bindings) = bindings.as_deref_mut() {
            let source = AnimationBindingSource {
                server: Some(server),
                skeleton_id: graph.skeleton_id,
                entity: None,
                ragdoll: None,
            };
            bindings.bind(
                source,
                skeleton,
                graph,
                &mut &mut character.animator,
                &mut character.scratch,
            );
        }
        evaluate_single_entity_with_runtime(
            skeleton,
            graph,
            &mut character.animator,
            AnimationEvalTargets {
                pose_output: &mut character.pose,
                skinning: &mut character.skinning,
                root_motion: None,
                morph_weights: None,
            },
            AnimationEvalOptions {
                dt: 1.0 / 60.0,
                asset_server: Some(server),
            },
            Entity::new(index as u32, 1),
            AnimationRuntimeInputs {
                skeleton_id: graph.skeleton_id,
                physics_world: None,
                entity_global: None,
                tag_events: None,
                engine_events: None,
                motion_match_lod_level: 0,
                motion_match_lod_config: None,
                motion_match_async_queries: None,
                scratch: &mut character.scratch,
                prefetch: None,
                debug: None,
            },
        );
        black_box(&character.pose);
        black_box(&character.skinning);
    }
}

pub struct LodCrowdWorkload {
    skeleton: Arc<Skeleton3D>,
    graph: Arc<AnimationGraph3D>,
    server: AssetServer,
    characters: Vec<Character>,
    bindings: Option<AnimationBindingCache>,
    lod: u8,
}

impl LodCrowdWorkload {
    pub fn new(count: usize, shared: bool, lod: u8) -> Self {
        Self::playing(workload(256), count, shared, lod)
    }

    /// The crowd playing clips whose curves hold `keys` keys, as a clip keyed on each of its
    /// frames does.
    pub fn keyed(count: usize, shared: bool, lod: u8, keys: u16) -> Self {
        Self::playing(keyed_workload(256, keys), count, shared, lod)
    }

    fn playing(
        (skeleton, graph, server): (Skeleton3D, AnimationGraph3D, AssetServer),
        count: usize,
        shared: bool,
        lod: u8,
    ) -> Self {
        let characters = characters(&skeleton, &graph, count, lod);
        Self {
            skeleton: Arc::new(skeleton),
            graph: Arc::new(graph),
            server,
            characters,
            bindings: shared.then(AnimationBindingCache::default),
            lod,
        }
    }

    pub fn frame(&mut self) {
        frame(
            &mut self.characters,
            &self.skeleton,
            &self.graph,
            &self.server,
            self.bindings.as_mut(),
        );
    }

    pub fn steady(&mut self) {
        for _ in 0..60 {
            self.frame();
        }
    }

    pub fn assert_layout(&self) {
        let evaluated = match self.lod {
            0 => 256,
            1 => 64,
            _ => 16,
        };
        for character in &self.characters {
            assert_eq!(character.scratch.arena.slot(0).bone_count(), evaluated);
            assert_eq!(character.scratch.model_space.len(), evaluated as usize);
            assert_eq!(character.pose.local_transforms.len(), 256);
            assert_eq!(character.skinning.matrices.len(), 256);
        }
    }
}
