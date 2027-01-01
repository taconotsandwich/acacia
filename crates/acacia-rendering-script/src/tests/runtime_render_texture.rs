use acacia_core::{TextureKind, TextureRef};
use acacia_gpu::{RuntimeRenderTextureRegistry, TextureFormat};
use acacia_rhi::GraphicsLimits;
use acacia_script_host::test_harness::ScriptHarness;
use acacia_script_rs::script::{Update, script};

use super::*;
use crate::script::RuntimeRenderTexture as ScriptRuntimeRenderTexture;

fn harness_with(limits: GraphicsLimits) -> (ScriptHarness, acacia_ecs::Entity) {
    let mut harness = ScriptHarness::new();
    harness.insert_resource(RuntimeRenderTextureRegistry::with_limits(limits));
    let node = harness.spawn();
    (harness, node)
}

#[test]
fn creation_refuses_zero_size_bad_format_and_side_over_limit() {
    let limits = GraphicsLimits {
        max_texture_dimension_2d: 16,
        ..GraphicsLimits::default()
    };
    let (mut harness, node) = harness_with(limits);
    harness.ctx(node, |ctx| {
        assert_eq!(
            RuntimeRenderTexture::new(ctx, RenderTextureDescriptor::ldr(0, 4)).err(),
            Some(RuntimeRenderTextureError::ZeroSize { width: 0, height: 4 })
        );
        assert_eq!(
            RuntimeRenderTexture::new(ctx, RenderTextureDescriptor::ldr(4, 0)).err(),
            Some(RuntimeRenderTextureError::ZeroSize { width: 4, height: 0 })
        );
        assert_eq!(
            RuntimeRenderTexture::new(
                ctx,
                RenderTextureDescriptor {
                    width: 4,
                    height: 4,
                    format: TextureFormat::Rgba8Unorm,
                }
            )
            .err(),
            Some(RuntimeRenderTextureError::UnsupportedFormat {
                format: TextureFormat::Rgba8Unorm,
            })
        );
        assert_eq!(
            RuntimeRenderTexture::new(ctx, RenderTextureDescriptor::hdr(17, 4)).err(),
            Some(RuntimeRenderTextureError::SideOverLimit {
                width: 17,
                height: 4,
                limit: 16,
            })
        );
    });
}

#[test]
fn missing_registry_returns_error() {
    let mut harness = ScriptHarness::new();
    let node = harness.spawn();
    harness.ctx(node, |ctx| {
        assert_eq!(
            RuntimeRenderTexture::create_ldr(ctx, 4, 4).err(),
            Some(RuntimeRenderTextureError::MissingResource(
                "RuntimeRenderTextureRegistry"
            ))
        );
    });
}

#[test]
fn descriptor_and_owner_properties_match_creation() {
    let (mut harness, node) = harness_with(GraphicsLimits::default());
    harness.ctx(node, |ctx| {
        let hdr = RuntimeRenderTexture::create_hdr(ctx, 8, 4).unwrap();
        assert_eq!(hdr.width(), 8);
        assert_eq!(hdr.height(), 4);
        assert_eq!(hdr.format(), TextureFormat::Rgba16Float);
        assert!(hdr.is_hdr());
        assert_eq!(crate::engine::runtime_render_texture_sample_count(&hdr), 1);

        let ldr = RuntimeRenderTexture::create_ldr(ctx, 4, 2).unwrap();
        assert_eq!(ldr.format(), TextureFormat::Rgba8UnormSrgb);
        assert!(!ldr.is_hdr());
    });
}

#[test]
fn texture_ref_and_drop_queue_destruction_once() {
    let (mut harness, node) = harness_with(GraphicsLimits::default());
    let (texture_ref, handle) = harness.ctx(node, |ctx| {
        let texture = RuntimeRenderTexture::create_ldr(ctx, 4, 4).unwrap();
        let texture_ref = TextureRef::from(&texture);
        assert_eq!(texture_ref.kind(), Some(TextureKind::RuntimeRenderTexture));
        let handle = texture.handle();
        drop(texture);
        (texture_ref, handle)
    });

    let next_ref = harness.ctx(node, |ctx| {
        let mut registry = ctx.resource_mut::<RuntimeRenderTextureRegistry>().unwrap();
        let dropped = registry.dropped_handles().take();
        assert_eq!(dropped, [handle]);
        assert!(registry.destroy(handle));
        drop(registry);

        let next = RuntimeRenderTexture::create_ldr(ctx, 4, 4).unwrap();
        TextureRef::from(&next)
    });
    assert_ne!(texture_ref, next_ref);
}

#[script(access(call_write(ScriptRuntimeRenderTexture)))]
#[derive(Clone, Default)]
struct TargetScript;

impl Update for TargetScript {
    fn update(&mut self, ctx: &mut ScriptCtx<'_>) {
        let texture = ScriptRuntimeRenderTexture::create_hdr(ctx, 4, 4).unwrap();
        assert_eq!(
            TextureRef::from(&texture).kind(),
            Some(TextureKind::RuntimeRenderTexture)
        );
    }
}

#[test]
fn declared_script_creates_render_texture() {
    let (mut harness, node) = harness_with(GraphicsLimits::default());
    harness.attach(node, TargetScript);
    harness.update();
}
