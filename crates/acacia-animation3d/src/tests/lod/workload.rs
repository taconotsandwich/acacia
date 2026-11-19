use super::*;
use glam::Quat;
use std::hint::black_box;
use std::time::{Duration, Instant};

struct Character {
    animator: Animator3D,
    scratch: AnimationEntityEvaluationScratch,
    pose: PoseOutput,
    skinning: SkinningData,
}

pub(super) fn workload(bones: u16) -> (Skeleton, AnimationGraph, AssetServer) {
    let id = AssetId::new();
    let mut skeleton = Skeleton::new(
        (0..bones).map(|bone| format!("bone_{bone}")).collect(),
        (0..bones)
            .map(|bone| {
                if bone == 0 {
                    -1
                } else {
                    ((bone - 1) / 4) as i16
                }
            })
            .collect(),
        vec![BoneTransform::IDENTITY; bones as usize],
        vec![Mat4::IDENTITY; bones as usize],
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
                translations: AnimationCurve::new(
                    [0.0, 2.0]
                        .map(|time| Keyframe {
                            time,
                            value: Vec3::Y * (bone as f32 * 0.001 + time * direction),
                        })
                        .to_vec(),
                    InterpolationMode::Linear,
                ),
                rotations: AnimationCurve::new(
                    [0.0, 2.0]
                        .map(|time| Keyframe {
                            time,
                            value: Quat::from_rotation_y(time * direction * 0.1),
                        })
                        .to_vec(),
                    InterpolationMode::Linear,
                ),
                scales: AnimationCurve::new(Vec::new(), InterpolationMode::Linear),
            });
        }
        clips.push(crate::test_assets::load(&mut server, AssetId::new(), &clip).id());
    }
    let mut graph = graph(id, clips[0]);
    graph.parameter_layout.float_names.insert("blend".into(), 0);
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

fn characters(
    skeleton: &Skeleton,
    graph: &AnimationGraph,
    count: usize,
    lod: u8,
) -> Vec<Character> {
    (0..count)
        .map(|index| {
            let mut animator =
                Animator3D::new(AssetId::NIL, graph.state_size, &graph.parameter_layout);
            animator.lod_level = lod;
            animator.speed = 0.5 + index as f32 / count as f32;
            animator.parameters.floats[0] = index as f32 / count as f32;
            Character {
                animator,
                scratch: AnimationEntityEvaluationScratch::default(),
                pose: PoseOutput::new(skeleton.bone_count),
                skinning: SkinningData {
                    matrices: Vec::new(),
                },
            }
        })
        .collect()
}

fn frame(
    characters: &mut [Character],
    skeleton: &Arc<Skeleton>,
    graph: &Arc<AnimationGraph>,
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
                &mut character.animator,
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

#[test]
#[ignore = "explicit single-threaded CPU measurement; no GPU, assets or camera required"]
fn measure_static_skeleton_crowd_by_lod() {
    let (skeleton, graph, server) = workload(256);
    let skeleton = Arc::new(skeleton);
    let graph = Arc::new(graph);
    for (count, shared) in [(1, false), (1, true), (64, false), (64, true)] {
        for lod in 0..=2 {
            let mut cold = Vec::new();
            let mut steady = Vec::new();
            for _ in 0..7 {
                let mut bindings = AnimationBindingCache::default();
                let mut characters = characters(&skeleton, &graph, count, lod);
                let start = Instant::now();
                frame(
                    &mut characters,
                    &skeleton,
                    &graph,
                    &server,
                    shared.then_some(&mut bindings),
                );
                cold.push(start.elapsed());
                let start = Instant::now();
                for _ in 0..60 {
                    frame(
                        &mut characters,
                        &skeleton,
                        &graph,
                        &server,
                        shared.then_some(&mut bindings),
                    );
                }
                steady.push(start.elapsed() / 60);
                let evaluated = if lod == 0 {
                    256
                } else if lod == 1 {
                    64
                } else {
                    16
                };
                for character in &characters {
                    assert_eq!(character.scratch.arena.slot(0).bone_count(), evaluated);
                    assert_eq!(character.scratch.model_space.len(), evaluated as usize);
                    assert_eq!(character.pose.local_transforms.len(), 256);
                    assert_eq!(character.skinning.matrices.len(), 256);
                }
            }
            cold.sort_unstable();
            steady.sort_unstable();
            let micros = |value: Duration| value.as_secs_f64() * 1_000_000.0;
            println!(
                "characters={count} shared={shared} lod={lod} cold_median_us={:.1} frame_median_us={:.1} per_character_us={:.2}",
                micros(cold[3]),
                micros(steady[3]),
                micros(steady[3]) / count as f64
            );
        }
    }
}
