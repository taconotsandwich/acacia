use super::{AstcBlock, AstcChannel, BufferUsages, TextureFormat, TextureUsages};

#[test]
fn usage_flags_compose_without_backend_values() {
    let buffer = BufferUsages::VERTEX | BufferUsages::COPY_DST;
    assert!(buffer.contains(BufferUsages::VERTEX));
    assert!(!buffer.contains(BufferUsages::STORAGE));

    let texture = TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING;
    assert!(texture.contains(TextureUsages::RENDER_ATTACHMENT));
}

#[test]
fn stable_format_codes_round_trip_without_gaps() {
    for code in 0..=71 {
        let format = TextureFormat::from_stable_code(code).unwrap();
        assert_eq!(format.stable_code(), code);
    }
    for code in 0x100..(0x100 + 14 * 3) {
        let format = TextureFormat::from_stable_code(code).unwrap();
        assert_eq!(format.stable_code(), code);
    }
    assert!(TextureFormat::from_stable_code(72).is_none());
    assert!(TextureFormat::from_stable_code(0xff).is_none());
    assert!(TextureFormat::from_stable_code(0x100 + 14 * 3).is_none());
}

#[test]
fn format_classification_handles_compound_formats() {
    assert!(TextureFormat::Bgra8UnormSrgb.is_srgb());
    assert!(
        TextureFormat::Astc {
            block: AstcBlock::B8x8,
            channel: AstcChannel::UnormSrgb,
        }
        .is_srgb()
    );
    assert!(TextureFormat::Depth32Float.is_depth_stencil());
    assert!(!TextureFormat::Rgba16Float.is_depth_stencil());
}
