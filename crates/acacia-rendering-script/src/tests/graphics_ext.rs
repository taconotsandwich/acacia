use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
use acacia_core::{AssetId, TextureRef};
use acacia_gpu::{RuntimeRenderTextureRegistry, RuntimeTextureRegistry, TextureFormat};
use acacia_render::engine::GraphicsBlitQueue;
use acacia_render::{Graphics, GraphicsError};
use acacia_script_host::test_harness::ScriptHarness;

use crate::{GraphicsScriptExt, RuntimeRenderTexture, RuntimeTexture};

fn harness() -> (ScriptHarness, acacia_ecs::Entity) {
    let mut harness = ScriptHarness::new();
    harness.insert_resource(RuntimeTextureRegistry::new());
    harness.insert_resource(RuntimeRenderTextureRegistry::new());
    harness.insert_resource(GraphicsBlitQueue::new());
    let node = harness.spawn();
    (harness, node)
}

#[test]
fn graphics_blit_queues_runtime_and_render_sources_in_call_order() {
    let (mut harness, node) = harness();
    harness.ctx(node, |ctx| {
        let runtime = RuntimeTexture::new(ctx, 4, 4, TextureFormat::Rgba8UnormSrgb).unwrap();
        let src_rt = RuntimeRenderTexture::create_ldr(ctx, 4, 4).unwrap();
        let dst_rt = RuntimeRenderTexture::create_ldr(ctx, 4, 4).unwrap();

        let runtime_ref = TextureRef::from(&runtime);
        let render_ref = TextureRef::from(&src_rt);
        Graphics::blit(ctx, runtime_ref, &dst_rt).unwrap();
        Graphics::blit(ctx, render_ref, &dst_rt).unwrap();

        let queued = ctx.resource_mut::<GraphicsBlitQueue>().unwrap().drain();
        assert_eq!(queued.len(), 2);
        assert_eq!(queued[0].source, runtime_ref);
        assert_eq!(
            queued[0].destination,
            crate::engine::runtime_render_texture_handle(&dst_rt)
        );
        assert_eq!(queued[1].source, render_ref);
        assert_eq!(
            queued[1].destination,
            crate::engine::runtime_render_texture_handle(&dst_rt)
        );
    });
}

#[test]
fn graphics_blit_refuses_nil_same_target_stale_handles_unloaded_assets_and_missing_queue() {
    let (mut harness, node) = harness();
    harness.ctx(node, |ctx| {
        let runtime = RuntimeTexture::new(ctx, 4, 4, TextureFormat::Rgba8UnormSrgb).unwrap();
        let src_rt = RuntimeRenderTexture::create_ldr(ctx, 4, 4).unwrap();
        let dst_rt = RuntimeRenderTexture::create_ldr(ctx, 4, 4).unwrap();

        assert_eq!(
            Graphics::blit(ctx, TextureRef::nil(), &dst_rt),
            Err(GraphicsError::NilBlitSource)
        );
        assert_eq!(
            Graphics::blit(ctx, TextureRef::from(&dst_rt), &dst_rt),
            Err(GraphicsError::SameBlitTarget)
        );

        let dead_runtime_ref = TextureRef::from(&runtime);
        let dead_runtime_handle = crate::engine::runtime_texture_handle(&runtime);
        ctx.resource_mut::<RuntimeTextureRegistry>()
            .unwrap()
            .destroy(dead_runtime_handle);
        assert_eq!(
            Graphics::blit(ctx, dead_runtime_ref, &dst_rt),
            Err(GraphicsError::StaleBlitSource)
        );

        let dead_render_ref = TextureRef::from(&src_rt);
        let dead_render_handle = crate::engine::runtime_render_texture_handle(&src_rt);
        ctx.resource_mut::<RuntimeRenderTextureRegistry>()
            .unwrap()
            .destroy(dead_render_handle);
        assert_eq!(
            Graphics::blit(ctx, dead_render_ref, &dst_rt),
            Err(GraphicsError::StaleBlitSource)
        );

        assert_eq!(
            Graphics::blit(
                ctx,
                texture_ref_from_parts(TextureRefParts::Texture(AssetId::new())),
                &dst_rt
            ),
            Err(GraphicsError::BlitAssetNotLoaded)
        );
        assert_eq!(
            Graphics::blit(
                ctx,
                texture_ref_from_parts(TextureRefParts::RenderTexture(AssetId::new())),
                &dst_rt
            ),
            Err(GraphicsError::BlitAssetNotLoaded)
        );

        let dst_handle = crate::engine::runtime_render_texture_handle(&dst_rt);
        ctx.resource_mut::<RuntimeRenderTextureRegistry>()
            .unwrap()
            .destroy(dst_handle);
        let fresh_runtime = RuntimeTexture::new(ctx, 4, 4, TextureFormat::Rgba8UnormSrgb).unwrap();
        assert_eq!(
            Graphics::blit(ctx, TextureRef::from(&fresh_runtime), &dst_rt),
            Err(GraphicsError::StaleBlitDestination)
        );

        assert!(ctx.resource::<GraphicsBlitQueue>().unwrap().is_empty());
    });

    let mut no_queue = ScriptHarness::new();
    no_queue.insert_resource(RuntimeTextureRegistry::new());
    no_queue.insert_resource(RuntimeRenderTextureRegistry::new());
    let entity = no_queue.spawn();
    no_queue.ctx(entity, |ctx| {
        let runtime = RuntimeTexture::new(ctx, 4, 4, TextureFormat::Rgba8UnormSrgb).unwrap();
        let dst = RuntimeRenderTexture::create_ldr(ctx, 4, 4).unwrap();
        assert_eq!(
            Graphics::blit(ctx, TextureRef::from(&runtime), &dst),
            Err(GraphicsError::MissingResource("GraphicsBlitQueue"))
        );
    });
}

#[test]
fn graphics_quality_level_reports_unassembled_automatic_and_unknown_levels() {
    let mut harness = ScriptHarness::new();
    let entity = harness.spawn();
    harness.ctx(entity, |ctx| {
        assert_eq!(Graphics::quality_level(ctx), None);
        assert_eq!(
            Graphics::set_quality_level(ctx, Some(0)),
            Err(GraphicsError::RenderersNotAssembled)
        );
        assert_eq!(
            Graphics::set_quality_level(ctx, None),
            Err(GraphicsError::RenderersNotAssembled)
        );
    });

    harness.insert_resource(acacia_render::CameraRenderers::default());
    harness.ctx(entity, |ctx| {
        assert_eq!(Graphics::quality_level(ctx), None);
        assert_eq!(Graphics::set_quality_level(ctx, None), Ok(()));
        assert_eq!(
            Graphics::set_quality_level(ctx, Some(0)),
            Err(GraphicsError::UnknownQualityLevel { level: 0, count: 0 })
        );
        assert_eq!(Graphics::quality_level(ctx), None);
    });
}

#[test]
fn graphics_active_msaa_and_device_limits_return_none_without_device_and_read_lowered_count() {
    use acacia_render::{MsaaSampleCount, RenderTargetSettings};

    let mut harness = ScriptHarness::new();
    let entity = harness.spawn();
    harness.ctx(entity, |ctx| {
        assert_eq!(Graphics::active_msaa_sample_count(ctx), None);
        assert_eq!(Graphics::device_limits(ctx), None);
    });

    let mut graphics = Graphics::default();
    graphics.set_msaa_sample_count(Some(MsaaSampleCount::Eight));
    harness.insert_resource(graphics);
    harness.insert_resource(RenderTargetSettings {
        sample_count: 4,
        ..RenderTargetSettings::default()
    });
    harness.ctx(entity, |ctx| {
        assert_eq!(Graphics::active_msaa_sample_count(ctx), Some(MsaaSampleCount::Four));
        assert_eq!(
            ctx.resource::<Graphics>().unwrap().msaa_sample_count(),
            Some(MsaaSampleCount::Eight)
        );
        assert_eq!(Graphics::device_limits(ctx), None);
    });

    harness.insert_resource(RenderTargetSettings {
        sample_count: 3,
        ..RenderTargetSettings::default()
    });
    harness.ctx(entity, |ctx| {
        assert_eq!(Graphics::active_msaa_sample_count(ctx), None);
    });
}
