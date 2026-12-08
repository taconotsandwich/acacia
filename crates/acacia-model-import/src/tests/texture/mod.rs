use super::*;

#[test]
fn extension_prefers_source_name() {
    let encoded = PassthroughEncoder
        .encode(TextureEncodeRequest {
            preserve_channels: false,
            bytes: b"not really an image",
            color_space: TextureColorSpace::Srgb,
            suggested_name: Some("textures/hair.TGA"),
        })
        .unwrap();
    assert_eq!(encoded.extension, "tga");
    assert_eq!(encoded.bytes, b"not really an image");

    let jpeg = PassthroughEncoder
        .encode(TextureEncodeRequest {
            preserve_channels: false,
            bytes: b"not jpeg",
            color_space: TextureColorSpace::Srgb,
            suggested_name: Some("textures/albedo.jpeg"),
        })
        .unwrap();
    assert_eq!(jpeg.extension, "jpg");
}

#[test]
fn extension_falls_back_to_magic_bytes() {
    let png = [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', 0, 1, 2];
    let encoded = PassthroughEncoder
        .encode(TextureEncodeRequest {
            preserve_channels: false,
            bytes: &png,
            color_space: TextureColorSpace::Linear,
            suggested_name: None,
        })
        .unwrap();
    assert_eq!(encoded.extension, "png");
}
