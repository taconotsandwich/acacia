use super::*;

#[test]
fn set_get_pixel_rgba8() {
    let mut reg = RuntimeTextureRegistry::new();
    let h = reg
        .create(4, 4, TextureFormat::Rgba8Unorm, &GraphicsLimits::default())
        .unwrap();
    reg.set_pixel(h, 1, 2, Vector4::new(1.0, 0.5, 0.0, 1.0)).unwrap();
    let px = reg.get_pixel(h, 1, 2).unwrap();
    assert!((px.x - 1.0).abs() < 0.01);
    assert!((px.y - 0.5).abs() < 0.01);
    assert!((px.z - 0.0).abs() < 0.01);
    assert!((px.w - 1.0).abs() < 0.01);
}

#[test]
fn rgba8_reads_each_stored_byte_back_as_its_own_channel() {
    let mut reg = RuntimeTextureRegistry::new();
    let h = reg
        .create(1, 1, TextureFormat::Rgba8Unorm, &GraphicsLimits::default())
        .unwrap();
    reg.set_pixels(h, &[51, 102, 255, 204]).unwrap();
    assert_eq!(reg.get_pixel(h, 0, 0), Ok(Vector4::new(0.2, 0.4, 1.0, 0.8)));
}

#[test]
fn an_srgb_texture_stores_the_encoded_color_of_the_value_a_shader_reads() {
    let mut reg = RuntimeTextureRegistry::new();
    let h = reg
        .create(1, 1, TextureFormat::Rgba8UnormSrgb, &GraphicsLimits::default())
        .unwrap();
    // 0.5 linear is byte 188 in sRGB; alpha is stored as it is.
    reg.set_pixel(h, 0, 0, Vector4::new(0.5, 2.0, -1.0, 0.5)).unwrap();
    assert_eq!(reg.get_pixels(h).unwrap(), &[188, 255, 0, 128]);
    let read = reg.get_pixel(h, 0, 0).unwrap();
    assert!((read.x - 0.502_886_5).abs() < 1e-5, "{read:?}");
    assert_eq!((read.y, read.z, read.w), (1.0, 0.0, 128.0 / 255.0));
}

#[test]
fn set_get_pixel_r8() {
    let mut reg = RuntimeTextureRegistry::new();
    let h = reg
        .create(2, 2, TextureFormat::R8Unorm, &GraphicsLimits::default())
        .unwrap();
    reg.set_pixel(h, 0, 0, Vector4::new(0.75, 0.0, 0.0, 0.0)).unwrap();
    let px = reg.get_pixel(h, 0, 0).unwrap();
    assert!((px.x - 0.75).abs() < 0.01);
    assert_eq!(px.y, 0.0);
}

#[test]
fn set_get_pixel_r32f() {
    let mut reg = RuntimeTextureRegistry::new();
    let h = reg
        .create(2, 2, TextureFormat::R32Float, &GraphicsLimits::default())
        .unwrap();
    reg.set_pixel(h, 1, 1, Vector4::new(3.5, 0.0, 0.0, 0.0)).unwrap();
    let px = reg.get_pixel(h, 1, 1).unwrap();
    assert!((px.x - 3.5).abs() < 1e-5);
}

#[test]
fn pixel_out_of_bounds() {
    let mut reg = RuntimeTextureRegistry::new();
    let h = reg
        .create(2, 2, TextureFormat::Rgba8Unorm, &GraphicsLimits::default())
        .unwrap();
    assert_eq!(
        reg.set_pixel(h, 2, 0, Vector4::ONE),
        Err(RuntimeTextureError::PixelOutOfBounds { x: 2, y: 0 })
    );
    assert_eq!(
        reg.get_pixel(h, 0, 2),
        Err(RuntimeTextureError::PixelOutOfBounds { x: 0, y: 2 })
    );
    assert!(reg.destroy(h));
    assert_eq!(reg.get_pixel(h, 0, 0), Err(RuntimeTextureError::InvalidHandle));
    assert_eq!(
        reg.set_pixel(h, 0, 0, Vector4::ONE),
        Err(RuntimeTextureError::InvalidHandle)
    );
}

#[test]
fn set_pixels_roundtrip() {
    let mut reg = RuntimeTextureRegistry::new();
    let h = reg
        .create(2, 2, TextureFormat::Rgba8Unorm, &GraphicsLimits::default())
        .unwrap();
    let data: Vec<u8> = (0..16).collect();
    reg.set_pixels(h, &data).unwrap();
    let got = reg.get_pixels(h).unwrap();
    assert_eq!(got, &data[..]);
}

#[test]
fn set_pixels_wrong_length() {
    let mut reg = RuntimeTextureRegistry::new();
    let h = reg
        .create(2, 2, TextureFormat::Rgba8Unorm, &GraphicsLimits::default())
        .unwrap();
    let data = vec![0u8; 8]; // too short
    assert_eq!(
        reg.set_pixels(h, &data),
        Err(RuntimeTextureError::DataLengthMismatch { expected: 16, found: 8 })
    );
}

#[test]
fn set_pixel_marks_dirty() {
    let mut reg = RuntimeTextureRegistry::new();
    let h = reg
        .create(2, 2, TextureFormat::Rgba8Unorm, &GraphicsLimits::default())
        .unwrap();
    assert!(!reg.get(h).unwrap().state.gpu_dirty);
    reg.set_pixel(h, 0, 0, Vector4::new(1.0, 0.0, 0.0, 1.0)).unwrap();
    assert!(reg.get(h).unwrap().state.gpu_dirty);
}

#[test]
fn f16_roundtrip() {
    let values = [0.0f32, 1.0, 0.5, -1.0, 65504.0];
    for &v in &values {
        let bytes = f16_to_bytes(v);
        let back = f16_from_bytes(&bytes);
        assert!(
            (back - v).abs() < 0.001 * v.abs().max(0.001),
            "f16 roundtrip failed for {v}: got {back}"
        );
    }
}

#[test]
fn half_float_subnormals_read_back_as_their_exact_value() {
    let mut reg = RuntimeTextureRegistry::new();
    let h = reg
        .create(1, 1, TextureFormat::Rg16Float, &GraphicsLimits::default())
        .unwrap();
    // The smallest subnormal half, then the one whose top mantissa bit alone is set.
    reg.set_pixels(h, &[0x01, 0x00, 0x00, 0x02]).unwrap();
    assert_eq!(
        reg.get_pixel(h, 0, 0),
        Ok(Vector4::new(2.0f32.powi(-24), 2.0f32.powi(-15), 0.0, 1.0))
    );
}

#[test]
fn from_u8_maps_each_texture_format_code() {
    let expected = [
        (0, Some(TextureFormat::Rgba8UnormSrgb)),
        (1, Some(TextureFormat::Rgba16Float)),
        (2, Some(TextureFormat::R32Float)),
        (3, Some(TextureFormat::Rgba32Float)),
        (4, Some(TextureFormat::Rg11B10Ufloat)),
        (5, Some(TextureFormat::Rgba8Unorm)),
        (6, Some(TextureFormat::Rg8Unorm)),
        (7, Some(TextureFormat::R8Unorm)),
        (8, Some(TextureFormat::Rg16Float)),
        (9, Some(TextureFormat::Depth32Float)),
        (10, Some(TextureFormat::Depth24Plus)),
        (11, Some(TextureFormat::Depth24PlusStencil8)),
        (12, None),
        (255, None),
    ];
    for (code, format) in expected {
        assert_eq!(crate::engine::texture_format_from_u8(code), format, "code {code}");
    }
}

#[test]
fn rg8_write_pixel_rounds_each_channel_to_nearest_byte() {
    let mut reg = RuntimeTextureRegistry::new();
    let h = reg
        .create(1, 1, TextureFormat::Rg8Unorm, &GraphicsLimits::default())
        .unwrap();
    reg.set_pixel(h, 0, 0, Vector4::new(0.5, 0.5, 0.0, 0.0)).unwrap();
    assert_eq!(reg.get_pixels(h).unwrap(), &[128, 128]);
}
