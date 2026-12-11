use super::*;
use acacia_ecs::World;

#[test]
fn lazy_init_no_op_without_settings_or_gpu() {
    // First early-return: `RenderTargetSettings` missing.
    let mut world = World::new();
    prepare_tilemap_render_resources_system(&mut world);
    assert!(world.get_resource::<TilemapRenderResources>().is_none());
}

#[test]
fn lazy_init_no_op_when_settings_present_but_gpu_missing() {
    // Second early-return: settings inserted, but no `GpuDevice` resource.
    // The system must reach the GPU check (skipping the first guard) and
    // still leave `TilemapRenderResources` unset without panicking.
    let mut world = World::new();
    world.insert_resource(RenderTargetSettings::default());
    prepare_tilemap_render_resources_system(&mut world);
    assert!(world.get_resource::<TilemapRenderResources>().is_none());
}
#[test]
fn lazy_init_waits_for_the_sprite_group_zero_layout() {
    // The tilemap pipeline binds `SpriteViewBuffer` at group 0, so it has
    // to be built from the sprite renderer's own layout object. Without
    // `SpriteRenderResources` there is no such object, and building one
    // here would produce a pipeline every tilemap draw is rejected against.
    let mut world = World::new();
    world.insert_resource(RenderTargetSettings::default());
    assert!(world.get_resource::<SpriteRenderResources>().is_none());
    prepare_tilemap_render_resources_system(&mut world);
    assert!(world.get_resource::<TilemapRenderResources>().is_none());
}

#[test]
fn tilemap_target_cache_transitions_pending_to_ready() {
    let target = RenderPassTarget2D {
        color_format: acacia_rhi::TextureFormat::Rgba16Float,
        sample_count: 4,
        space: SpriteTargetSpace::SceneReferred,
        lit: false,
    };
    let mut cache: HashMap<RenderPassTarget2D, CachedTilemapPipeline<u32>> = HashMap::new();
    let mut errors: Vec<String> = Vec::new();

    // First demand stays pending without logging an error.
    let first = resolve_cached_tilemap_target(
        &mut cache,
        target,
        || Err(ShaderError::Gpu(GpuError::PipelineNotReady)),
        |error| errors.push(error.to_string()),
    );
    assert_eq!(first, None);
    assert!(errors.is_empty());
    assert_eq!(cache.get(&target), Some(&CachedTilemapPipeline::Pending));

    // A second pending lookup re-probes and stays pending silently.
    let mut second_calls = 0;
    let second = resolve_cached_tilemap_target(
        &mut cache,
        target,
        || {
            second_calls += 1;
            Err(ShaderError::Gpu(GpuError::PipelineNotReady))
        },
        |error| errors.push(error.to_string()),
    );
    assert_eq!(second, None);
    assert_eq!(second_calls, 1);
    assert!(errors.is_empty());
    assert_eq!(cache.get(&target), Some(&CachedTilemapPipeline::Pending));

    // Once ready, the pipeline publishes and subsequent calls hit cache.
    let third = resolve_cached_tilemap_target(&mut cache, target, || Ok(7), |error| errors.push(error.to_string()));
    assert_eq!(third, Some(7));
    assert!(errors.is_empty());

    let mut rebuilt = false;
    let fourth = resolve_cached_tilemap_target(
        &mut cache,
        target,
        || {
            rebuilt = true;
            Ok(99)
        },
        |error| errors.push(error.to_string()),
    );
    assert!(!rebuilt);
    assert_eq!(fourth, Some(7));
}

#[test]
fn tilemap_target_cache_transitions_pending_to_failed_and_reports_once() {
    let target = RenderPassTarget2D {
        color_format: acacia_rhi::TextureFormat::Rgba8UnormSrgb,
        sample_count: 1,
        space: SpriteTargetSpace::Linear,
        lit: true,
    };
    let mut cache: HashMap<RenderPassTarget2D, CachedTilemapPipeline<u32>> = HashMap::new();
    let mut errors: Vec<String> = Vec::new();

    assert_eq!(
        resolve_cached_tilemap_target(
            &mut cache,
            target,
            || Err(ShaderError::Gpu(GpuError::PipelineNotReady)),
            |error| errors.push(error.to_string()),
        ),
        None
    );
    assert!(errors.is_empty());

    let failed = resolve_cached_tilemap_target(
        &mut cache,
        target,
        || {
            Err(ShaderError::Gpu(GpuError::ShaderCompilation(
                "tilemap fs invalid".into(),
            )))
        },
        |error| errors.push(error.to_string()),
    );
    assert_eq!(failed, None);
    assert_eq!(errors, vec!["shader compilation failed: tilemap fs invalid"]);
    assert_eq!(cache.get(&target), Some(&CachedTilemapPipeline::Failed));

    let mut retried = false;
    let repeated = resolve_cached_tilemap_target(
        &mut cache,
        target,
        || {
            retried = true;
            Ok(5)
        },
        |error| errors.push(error.to_string()),
    );
    assert_eq!(repeated, None);
    assert!(!retried);
    assert_eq!(errors.len(), 1);
}
