use acacia_core::{Color, TextureKind, TextureRef, TextureWrapMode};
use acacia_gpu::{RuntimeTextureRegistry, TextureFilterMode, TextureFormat};
use acacia_rhi::GraphicsLimits;
use acacia_script_host::test_harness::ScriptHarness;
use acacia_script_rs::script::{Update, script};

use super::*;
use crate::script::RuntimeTexture as ScriptRuntimeTexture;

fn harness_with(limits: GraphicsLimits) -> (ScriptHarness, acacia_ecs::Entity) {
    let mut harness = ScriptHarness::new();
    harness.insert_resource(RuntimeTextureRegistry::with_limits(limits));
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
            RuntimeTexture::new(ctx, 0, 4, TextureFormat::Rgba8Unorm).err(),
            Some(RuntimeTextureError::ZeroSize { width: 0, height: 4 })
        );
        assert_eq!(
            RuntimeTexture::new(ctx, 4, 0, TextureFormat::Rgba8Unorm).err(),
            Some(RuntimeTextureError::ZeroSize { width: 4, height: 0 })
        );
        assert_eq!(
            RuntimeTexture::new(ctx, 4, 4, TextureFormat::Rgba32Float).err(),
            Some(RuntimeTextureError::UnsupportedFormat {
                format: TextureFormat::Rgba32Float,
            })
        );
        assert_eq!(
            RuntimeTexture::new(ctx, 17, 4, TextureFormat::Rgba8Unorm).err(),
            Some(RuntimeTextureError::SideOverLimit {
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
            RuntimeTexture::new(ctx, 2, 2, TextureFormat::Rgba8Unorm).err(),
            Some(RuntimeTextureError::MissingResource("RuntimeTextureRegistry"))
        );
    });
}

#[test]
fn pixel_writes_read_back_equal_and_apply_marks_dirty() {
    let (mut harness, node) = harness_with(GraphicsLimits::default());
    harness.ctx(node, |ctx| {
        let texture = RuntimeTexture::new(ctx, 2, 2, TextureFormat::Rgba8Unorm).unwrap();
        assert_eq!(texture.width(), 2);
        assert_eq!(texture.height(), 2);
        assert_eq!(
            crate::engine::runtime_texture_format(&texture),
            TextureFormat::Rgba8Unorm
        );
        assert_eq!(crate::engine::runtime_texture_sample_count(&texture), 1);

        let color = Color::new(0.2, 0.4, 1.0, 0.8);
        texture.set_pixel(ctx, 1, 0, color).unwrap();
        assert_eq!(texture.get_pixel(ctx, 1, 0).unwrap(), color);
        assert_eq!(
            texture.set_pixel(ctx, 2, 0, color).err(),
            Some(RuntimeTextureError::PixelOutOfBounds { x: 2, y: 0 })
        );
        assert_eq!(
            texture.get_pixel(ctx, 0, 2).err(),
            Some(RuntimeTextureError::PixelOutOfBounds { x: 0, y: 2 })
        );

        let raw: Vec<u8> = (0..16).collect();
        texture.set_pixels(ctx, &raw).unwrap();
        assert_eq!(texture.get_pixels(ctx).unwrap(), raw);
        assert_eq!(
            texture.set_pixels(ctx, &[1, 2, 3]).err(),
            Some(RuntimeTextureError::DataLengthMismatch { expected: 16, found: 3 })
        );

        texture.set_filter_mode(ctx, TextureFilterMode::Point).unwrap();
        texture.set_wrap_mode(ctx, TextureWrapMode::Clamp).unwrap();
        {
            let mut reg = ctx.resource_mut::<RuntimeTextureRegistry>().unwrap();
            let entry = reg.get_mut(texture.handle()).unwrap();
            assert_eq!(entry.filter_mode, TextureFilterMode::Point);
            assert_eq!(entry.wrap_mode, TextureWrapMode::Clamp);
            RuntimeTextureState::of_mut(entry).gpu_dirty = false;
        }
        texture.apply(ctx).unwrap();
        let reg = ctx.resource::<RuntimeTextureRegistry>().unwrap();
        let entry = reg.get(texture.handle()).unwrap();
        assert!(RuntimeTextureState::of(entry).gpu_dirty);
        assert!(RuntimeTextureState::of(entry).gpu_texture.is_none());
    });
}

#[test]
fn texture_ref_and_drop_queue_destruction_once() {
    let (mut harness, node) = harness_with(GraphicsLimits::default());
    let (texture_ref, handle) = harness.ctx(node, |ctx| {
        let texture = RuntimeTexture::new(ctx, 2, 2, TextureFormat::Rgba8Unorm).unwrap();
        let texture_ref = TextureRef::from(&texture);
        assert_eq!(texture_ref.kind(), Some(TextureKind::RuntimeTexture));
        let handle = texture.handle();
        drop(texture);
        (texture_ref, handle)
    });

    let next_ref = harness.ctx(node, |ctx| {
        let mut registry = ctx.resource_mut::<RuntimeTextureRegistry>().unwrap();
        let dropped = registry.dropped_handles().take();
        assert_eq!(dropped, [handle]);
        assert!(registry.destroy(handle));
        drop(registry);

        let next = RuntimeTexture::new(ctx, 2, 2, TextureFormat::Rgba8Unorm).unwrap();
        TextureRef::from(&next)
    });
    assert_ne!(texture_ref, next_ref);
}

#[script(access(call_read(ScriptRuntimeTexture), call_write(ScriptRuntimeTexture)))]
#[derive(Clone, Default)]
struct PixelScript;

impl Update for PixelScript {
    fn update(&mut self, ctx: &mut ScriptCtx<'_>) {
        let texture = ScriptRuntimeTexture::new(ctx, 1, 1, TextureFormat::Rgba8Unorm).unwrap();
        let expected = Color::new(1.0, 0.5, 0.0, 1.0);
        texture.set_pixel(ctx, 0, 0, expected).unwrap();
        assert_eq!(texture.get_pixels(ctx).unwrap(), [255, 128, 0, 255]);
    }
}

#[test]
fn declared_script_writes_and_reads_runtime_texture_pixels() {
    let (mut harness, node) = harness_with(GraphicsLimits::default());
    harness.attach(node, PixelScript);
    harness.update();
}
