use super::*;

#[test]
fn create_and_get() {
    let mut reg = RuntimeTextureRegistry::new();
    let h = reg
        .create(4, 4, TextureFormat::Rgba8Unorm, &GraphicsLimits::default())
        .unwrap();
    let tex = reg.get(h).unwrap();
    assert_eq!(tex.width, 4);
    assert_eq!(tex.height, 4);
    assert_eq!(tex.state.cpu_buffer.len(), 4 * 4 * 4);
}

#[test]
fn create_zero_size_fails() {
    let mut reg = RuntimeTextureRegistry::new();
    let limits = GraphicsLimits::default();
    assert_eq!(
        reg.create(0, 4, TextureFormat::Rgba8Unorm, &limits),
        Err(RuntimeTextureError::ZeroSize { width: 0, height: 4 })
    );
    assert_eq!(
        reg.create(4, 0, TextureFormat::Rgba8Unorm, &limits),
        Err(RuntimeTextureError::ZeroSize { width: 4, height: 0 })
    );
    assert_eq!(reg.textures.len(), 0);
}

#[test]
fn create_rejects_render_only_formats() {
    let mut reg = RuntimeTextureRegistry::new();
    for format in [TextureFormat::Rgba32Float, TextureFormat::Rg11B10Ufloat] {
        assert_eq!(
            reg.create(4, 4, format, &GraphicsLimits::default()),
            Err(RuntimeTextureError::UnsupportedFormat { format })
        );
    }
    assert_eq!(reg.textures.len(), 0);
}

#[test]
fn create_rejects_a_side_past_the_device_limit() {
    let mut reg = RuntimeTextureRegistry::new();
    let limits = GraphicsLimits::default();
    let limit = limits.max_texture_dimension_2d;
    for (width, height) in [(limit + 1, 1), (1, limit + 1), (limit + 1, limit + 1)] {
        assert_eq!(
            reg.create(width, height, TextureFormat::R8Unorm, &limits),
            Err(RuntimeTextureError::SideOverLimit { width, height, limit })
        );
    }
    let narrow = GraphicsLimits {
        max_texture_dimension_2d: 16,
        ..GraphicsLimits::default()
    };
    assert_eq!(
        reg.create(17, 16, TextureFormat::Rgba8Unorm, &narrow),
        Err(RuntimeTextureError::SideOverLimit {
            width: 17,
            height: 16,
            limit: 16
        })
    );
    assert_eq!(reg.textures.len(), 0);

    let h = reg.create(16, 16, TextureFormat::Rgba8Unorm, &narrow).unwrap();
    assert_eq!(reg.get_pixels(h).map(<[u8]>::len), Some(16 * 16 * 4));
    let h = reg.create(limit, 1, TextureFormat::R8Unorm, &limits).unwrap();
    assert_eq!(reg.get_pixels(h).map(<[u8]>::len), Some(limit as usize));
}

#[test]
fn the_gpu_texture_is_refused_past_the_device_limit() {
    let fixture = crate::test_helpers::backend::Fixture::with_limits(GraphicsLimits {
        max_texture_dimension_2d: 64,
        ..GraphicsLimits::default()
    });
    let mut reg = RuntimeTextureRegistry::new();
    let mut textures = TextureStore::new();
    let h = reg
        .create(65, 1, TextureFormat::Rgba8Unorm, &GraphicsLimits::default())
        .unwrap();
    assert!(reg.ensure_gpu_texture(h, &fixture.gpu, &mut textures).is_none());
    assert!(reg.get(h).unwrap().state.gpu_texture.is_none());
}

#[test]
fn create_rejects_a_byte_size_that_overflows_before_the_side_limit() {
    let mut reg = RuntimeTextureRegistry::new();
    let format = TextureFormat::Rgba16Float;
    assert_eq!(
        reg.create(u32::MAX, u32::MAX, format, &GraphicsLimits::default()),
        Err(RuntimeTextureError::SizeOverflow {
            width: u32::MAX,
            height: u32::MAX,
            format
        })
    );
    assert_eq!(reg.textures.len(), 0);
}

#[cfg(target_pointer_width = "64")]
#[test]
fn create_reports_pixels_the_allocator_cannot_hold() {
    let mut reg = RuntimeTextureRegistry::new();
    let unlimited = GraphicsLimits {
        max_texture_dimension_2d: u32::MAX,
        ..GraphicsLimits::default()
    };
    let bytes = u32::MAX as usize * u32::MAX as usize;
    assert_eq!(
        reg.create(u32::MAX, u32::MAX, TextureFormat::R8Unorm, &unlimited),
        Err(RuntimeTextureError::Allocation {
            width: u32::MAX,
            height: u32::MAX,
            bytes
        })
    );
    assert_eq!(reg.textures.len(), 0);
}

#[test]
fn destroy_invalidates_handle() {
    let mut reg = RuntimeTextureRegistry::new();
    let h = reg
        .create(2, 2, TextureFormat::Rgba8Unorm, &GraphicsLimits::default())
        .unwrap();
    assert!(reg.destroy(h));
    assert!(reg.get(h).is_none());
}

#[test]
fn cpu_destroy_rejects_gpu_backed_texture() {
    let Some(gpu) = crate::test_helpers::try_init_gpu() else {
        return;
    };
    let mut reg = RuntimeTextureRegistry::new();
    let mut textures = TextureStore::new();
    let h = reg
        .create(2, 2, TextureFormat::Rgba8Unorm, &GraphicsLimits::default())
        .unwrap();
    let gpu_texture = reg.ensure_gpu_texture(h, &gpu, &mut textures).unwrap();

    assert!(!reg.destroy(h));
    assert!(textures.view(gpu_texture).is_ok());
    assert!(reg.destroy_with_gpu_texture(h, &mut textures));
    assert!(textures.view(gpu_texture).is_err());
}

#[test]
fn stale_handle_after_reuse() {
    let mut reg = RuntimeTextureRegistry::new();
    let h1 = reg
        .create(2, 2, TextureFormat::Rgba8Unorm, &GraphicsLimits::default())
        .unwrap();
    reg.destroy(h1);
    let h2 = reg
        .create(4, 4, TextureFormat::Rgba8Unorm, &GraphicsLimits::default())
        .unwrap();
    // h1 is stale, h2 reuses the slot
    assert!(reg.get(h1).is_none());
    let tex2 = reg.get(h2).unwrap();
    assert_eq!(tex2.width, 4);
}

#[test]
fn handle_bits_roundtrip() {
    let mut reg = RuntimeTextureRegistry::new();
    let h = reg
        .create(2, 2, TextureFormat::Rgba8Unorm, &GraphicsLimits::default())
        .unwrap();
    let bits = h.value();
    let h2: Handle<RuntimeTextureEntry> = Handle::from_bits(bits).unwrap();
    assert!(reg.get(h2).is_some());
}

mod pixels;

#[test]
fn error_codes_are_the_places_of_the_csharp_enum() {
    let (width, height, format) = (1, 1, TextureFormat::Rgba8Unorm);
    let errors = [
        RuntimeTextureError::ZeroSize { width, height },
        RuntimeTextureError::UnsupportedFormat { format },
        RuntimeTextureError::SizeOverflow { width, height, format },
        RuntimeTextureError::SideOverLimit {
            width,
            height,
            limit: 1,
        },
        RuntimeTextureError::Allocation {
            width,
            height,
            bytes: 4,
        },
        RuntimeTextureError::InvalidHandle,
        RuntimeTextureError::PixelOutOfBounds { x: 1, y: 1 },
        RuntimeTextureError::DataLengthMismatch { expected: 4, found: 3 },
        RuntimeTextureError::MissingResource("RuntimeTextureRegistry"),
    ];
    assert_eq!(
        errors.map(crate::engine::runtime_texture_error_code),
        [0, 1, 2, 3, 4, 5, 6, 7, 8]
    );
}
