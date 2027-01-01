use acacia_render::camera::{CurrentRenderCameraOutput, EnvironmentEffects};
use acacia_render::motion::{MOTION, MOTION_FORMAT};
use acacia_render::{CameraClearMode, engine::RhiRenderGraph};
use acacia_rhi::TextureFormat;
use glam::Vec2;

use super::{loaded_atlas, loaded_sprite, make_global, world_with_camera};
use crate::atlas_index::{SpriteAtlasIndex, SpriteNormalIndex};
use crate::gpu_table::SpriteGpuTable;

#[test]
fn motion_pass_requires_requested_motion_depth_and_a_motion_target() {
    let mut world = world_with_camera((64, 64));
    let entity = world.spawn();
    world.add_component(
        entity,
        crate::engine::sprite_renderer_from_handle(loaded_sprite(loaded_atlas())),
    );
    world.add_component(entity, make_global(Vec2::ZERO));

    let mut table = SpriteGpuTable::new();
    let mut atlases = SpriteAtlasIndex::new();
    let mut normals = SpriteNormalIndex::new();
    table.sync_cpu(&mut world, &mut atlases, &mut normals, true);
    assert_eq!(table.live_count(), 1);
    world.insert_resource(table);

    for requested in [false, true] {
        world.insert_resource(CurrentRenderCameraOutput {
            clear_mode: CameraClearMode::SolidColor,
            clears_color: true,
            clears_depth: true,
            draws_sky: false,
            environment_effects: EnvironmentEffects::ALL,
            pre_exposure: 1.0,
            capture: false,
            motion_vectors: requested,
            jitters: false,
        });
        for has_target in [false, true] {
            for depth in [None, Some(TextureFormat::Depth32Float)] {
                let mut graph = RhiRenderGraph::new(64, 64);
                graph.add_pass("opaque", |builder| {
                    builder.write_depth("depth", TextureFormat::Depth32Float);
                    if has_target {
                        builder.write_color(MOTION, MOTION_FORMAT);
                    }
                });

                crate::render_feature::motion::build(&mut graph, &world, depth, false);

                let expected = if requested && has_target && depth.is_some() {
                    vec!["opaque", "world_sprite_motion"]
                } else {
                    vec!["opaque"]
                };
                assert_eq!(
                    acacia_render::debug::pass_names(&graph),
                    expected,
                    "requested={requested}, target={has_target}, depth={depth:?}"
                );
            }
        }
    }
}

#[test]
fn motion_pipeline_cache_transitions_pending_to_ready_and_invalidates_on_target_change() {
    use crate::render_feature::motion::{MotionPipelineCache, MotionTargetKey, Target, resolve_motion_gpu};
    use acacia_gpu::{GpuDeviceId, GpuError};
    use acacia_shader::ShaderError;

    let key = MotionTargetKey {
        device: GpuDeviceId::default(),
        target: Target {
            depth: TextureFormat::Depth32Float,
            samples: 4,
            bindless: true,
        },
        view_layout: 1u32,
        atlas_layout: 2u32,
    };
    let mut cache: MotionPipelineCache<MotionTargetKey<u32>, u32> = MotionPipelineCache::Empty;
    let mut frame = Some(9);

    // Pending compilation returns Ok(None) without warning and resets motion continuity.
    let pending = resolve_motion_gpu(&mut cache, &mut frame, key.clone(), || {
        Err(ShaderError::Gpu(GpuError::PipelineNotReady))
    });
    assert!(matches!(pending, Ok(None)));
    assert_eq!(frame, None);
    assert!(matches!(cache, MotionPipelineCache::Pending(_)));

    // Subsequent frame transitions from Pending to Ready once compilation finishes.
    let ready = resolve_motion_gpu(&mut cache, &mut frame, key.clone(), || Ok(42));
    assert_eq!(ready.unwrap(), Some(&42));
    frame = Some(10);

    // Matching target reuses the ready pipeline without rebuilding.
    let mut rebuilt = false;
    let cached = resolve_motion_gpu(&mut cache, &mut frame, key.clone(), || {
        rebuilt = true;
        Ok(99)
    });
    assert!(!rebuilt);
    assert_eq!(cached.unwrap(), Some(&42));
    assert_eq!(frame, Some(10));

    // A different target invalidates the cached pipeline and triggers a rebuild.
    let mut other_key = key;
    other_key.target.samples = 1;
    let rebuilt_ready = resolve_motion_gpu(&mut cache, &mut frame, other_key, || Ok(77));
    assert_eq!(rebuilt_ready.unwrap(), Some(&77));
    assert_eq!(frame, None);
}

#[test]
fn motion_pipeline_cache_transitions_pending_to_failed_once_per_target() {
    use crate::render_feature::motion::{MotionPipelineCache, MotionTargetKey, Target, resolve_motion_gpu};
    use acacia_gpu::{GpuDeviceId, GpuError};
    use acacia_shader::ShaderError;

    let key = MotionTargetKey {
        device: GpuDeviceId::default(),
        target: Target {
            depth: TextureFormat::Depth32Float,
            samples: 1,
            bindless: false,
        },
        view_layout: 1u32,
        atlas_layout: 2u32,
    };
    let mut cache: MotionPipelineCache<MotionTargetKey<u32>, u32> = MotionPipelineCache::Empty;
    let mut frame = Some(3);

    assert!(matches!(
        resolve_motion_gpu(&mut cache, &mut frame, key.clone(), || {
            Err(ShaderError::Gpu(GpuError::PipelineNotReady))
        }),
        Ok(None)
    ));

    let failed = resolve_motion_gpu(&mut cache, &mut frame, key.clone(), || {
        Err(ShaderError::Gpu(GpuError::ShaderCompilation(
            "motion entry missing".into(),
        )))
    });
    assert!(matches!(
        failed,
        Err(ShaderError::Gpu(GpuError::ShaderCompilation(ref message))) if message == "motion entry missing"
    ));
    assert!(matches!(cache, MotionPipelineCache::Failed(_)));

    // Repeating the same failed target stays silent without rebuilding.
    let mut retried = false;
    let repeated = resolve_motion_gpu(&mut cache, &mut frame, key.clone(), || {
        retried = true;
        Ok(1)
    });
    assert!(!retried);
    assert!(matches!(repeated, Ok(None)));

    // Changing the target allows building again.
    let mut next_key = key;
    next_key.atlas_layout = 3;
    let recovered = resolve_motion_gpu(&mut cache, &mut frame, next_key, || Ok(8));
    assert_eq!(recovered.unwrap(), Some(&8));
}
