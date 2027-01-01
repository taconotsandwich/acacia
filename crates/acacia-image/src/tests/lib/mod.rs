use super::*;
use acacia_core::AssetId;

#[cfg(feature = "codecs")]
fn minimal_2x2_png() -> Vec<u8> {
    // A minimal 2x2 red PNG (RGBA).
    // Created programmatically via the image crate.
    let mut buf = Vec::new();
    let encoder = image::codecs::png::PngEncoder::new(std::io::Cursor::new(&mut buf));
    use image::ImageEncoder;
    // 2x2 RGBA red pixels
    let data: [u8; 16] = [
        255, 0, 0, 255, // (0,0) red
        0, 255, 0, 255, // (1,0) green
        0, 0, 255, 255, // (0,1) blue
        255, 255, 0, 255, // (1,1) yellow
    ];
    encoder
        .write_image(&data, 2, 2, image::ExtendedColorType::Rgba8)
        .expect("encode failed");
    buf
}

fn load_context(extension: &str) -> LoadContext {
    let mut ctx = LoadContext::new(AssetId::new());
    ctx.extension = Some(extension.to_string());
    ctx
}

/// A 2x2 RGBA8 ATEX texture with one extra mip, shaped exactly like a
/// transcoded import-pipeline artifact.
fn atex_rgba8_2x2_mips() -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(ATEX_MAGIC);
    bytes.extend_from_slice(&ATEX_VERSION.to_le_bytes());
    bytes.extend_from_slice(&2u32.to_le_bytes());
    bytes.extend_from_slice(&2u32.to_le_bytes());
    bytes.extend_from_slice(&ImageFormat::Rgba8.stable_id().to_le_bytes());
    bytes.extend_from_slice(&2u32.to_le_bytes());
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&[255u8; 16]);
    bytes.extend_from_slice(&4u32.to_le_bytes());
    bytes.extend_from_slice(&[128u8; 4]);
    bytes
}

#[cfg(not(feature = "codecs"))]
#[test]
fn codec_less_loose_load_reports_the_asset_and_the_missing_codecs() {
    let loader = ImageLoader;
    let id = AssetId::new();
    let mut ctx = LoadContext::new(id);
    ctx.extension = Some("png".to_string());
    // A PNG signature so the bytes are unambiguously a loose source image.
    let err = loader
        .load(b"\x89PNG\r\n\x1a\n", &mut ctx)
        .expect_err("codec-less builds must reject loose images");
    let message = err.to_string();
    assert!(message.contains(&id.to_string()), "{message}");
    assert!(message.contains("runtime_codecs"), "{message}");
    assert!(message.contains("ATEX"), "{message}");
}

#[cfg(feature = "codecs")]
#[test]
fn image_loader_decodes_png() {
    let png_bytes = minimal_2x2_png();
    let loader = ImageLoader;
    let mut ctx = load_context("png");
    let img = loader.load(&png_bytes, &mut ctx).expect("should decode");
    assert_eq!(img.width, 2);
    assert_eq!(img.height, 2);
    assert_eq!(img.format, ImageFormat::Rgba8);
    assert_eq!(img.data.len(), 16); // 2*2*4
    assert_eq!(img.mip_level_count(), 1);
    assert!(img.is_data_complete());
}

#[test]
fn physical_extent_block_aligns_compressed_mips() {
    // Uncompressed (1x1 blocks): identity.
    assert_eq!(ImageFormat::Rgba8.physical_extent(32, 32), (32, 32));
    assert_eq!(ImageFormat::Rgba8.physical_extent(2, 1), (2, 1));

    // BC7 (4x4 blocks): aligned mips stay put; sub-block mips round up to
    // one full block so wgpu accepts the copy extent.
    assert_eq!(ImageFormat::Bc7.physical_extent(32, 32), (32, 32));
    assert_eq!(ImageFormat::Bc7.physical_extent(8, 8), (8, 8));
    assert_eq!(ImageFormat::Bc7.physical_extent(2, 2), (4, 4));
    assert_eq!(ImageFormat::Bc7.physical_extent(1, 1), (4, 4));
    // Non-power-of-two rounds up to whole blocks.
    assert_eq!(ImageFormat::Bc7.physical_extent(30, 30), (32, 32));
}

#[cfg(feature = "codecs")]
#[test]
fn image_loader_rejects_corrupt_data() {
    let loader = ImageLoader;
    let mut ctx = load_context("png");
    let result = loader.load(&[0xFF, 0xFE, 0x00], &mut ctx);
    assert!(result.is_err());
}

#[test]
fn image_format_storage_layout() {
    assert_eq!(ImageFormat::Rgba8.bytes_per_block(), 4);
    assert_eq!(ImageFormat::Bc7.bytes_per_block(), 16);
    assert_eq!(ImageFormat::Astc4x4.block_dimensions(), (4, 4));
    assert_eq!(ImageFormat::Etc2.data_len_for_extent(5, 5), 64);
}

#[test]
fn image_pixel_count() {
    let img = Texture {
        width: 10,
        height: 20,
        format: ImageFormat::Rgba8,
        data: vec![0; 800],
        mips: Vec::new(),
    };
    assert_eq!(img.pixel_count(), 200);
    assert_eq!(img.expected_data_len(), 800);
    assert!(img.is_data_complete());
}

#[test]
fn image_loader_registers_baked_and_authored_image_extensions() {
    let loader = ImageLoader;
    assert_eq!(
        loader.extensions(),
        &["acaciadata", "png", "jpg", "jpeg", "bmp", "tga", "gif"]
    );
}

#[test]
fn image_loader_requires_a_registered_extension() {
    let mut ctx = LoadContext::new(AssetId::new());
    // Not ATEX: nothing in the bytes can stand in for the missing name.
    let error = ImageLoader
        .load(b"\x89PNG\r\n\x1a\n", &mut ctx)
        .expect_err("missing extension must be rejected");
    assert!(error.to_string().contains("no registered extension"));
}

#[test]
fn image_loader_rejects_source_bytes_for_native_texture_extension() {
    let mut ctx = load_context("acaciadata");
    let error = ImageLoader
        .load(b"\x89PNG\r\n\x1a\n", &mut ctx)
        .expect_err("baked textures must only decode ATEX");
    assert!(error.to_string().contains("ATEX"));
}

#[cfg(feature = "codecs")]
#[test]
fn image_loader_rejects_payload_for_a_different_source_extension() {
    let png_bytes = minimal_2x2_png();
    let mut ctx = load_context("jpg");
    assert!(ImageLoader.load(&png_bytes, &mut ctx).is_err());
}

#[test]
fn image_loader_decodes_extensionless_packed_atex() {
    let bytes = atex_rgba8_2x2_mips();

    let loader = ImageLoader;
    let mut ctx = LoadContext::new(AssetId::new());
    let img = loader.load(&bytes, &mut ctx).expect("should decode ATEX");
    assert_eq!(img.width, 2);
    assert_eq!(img.height, 2);
    assert_eq!(img.format, ImageFormat::Rgba8);
    assert_eq!(img.mip_level_count(), 2);
    assert_eq!(img.mip_level(1).unwrap().width, 1);
    assert!(img.is_data_complete());
}

#[test]
fn image_loader_decodes_packed_atex_with_source_extension() {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"ATEX");
    bytes.extend_from_slice(&ATEX_VERSION.to_le_bytes());
    bytes.extend_from_slice(&4u32.to_le_bytes());
    bytes.extend_from_slice(&4u32.to_le_bytes());
    bytes.extend_from_slice(&ImageFormat::Bc7.stable_id().to_le_bytes());
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&[0u8; 16]);

    let loader = ImageLoader;
    let mut ctx = load_context("png");
    let img = loader.load(&bytes, &mut ctx).expect("should decode ATEX");
    assert_eq!(img.format, ImageFormat::Bc7);
    assert_eq!(img.expected_data_len(), 16);
    assert!(img.is_data_complete());
}

#[test]
fn image_loader_rejects_bad_atex_length() {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"ATEX");
    bytes.extend_from_slice(&ATEX_VERSION.to_le_bytes());
    bytes.extend_from_slice(&4u32.to_le_bytes());
    bytes.extend_from_slice(&4u32.to_le_bytes());
    bytes.extend_from_slice(&ImageFormat::Bc7.stable_id().to_le_bytes());
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&15u32.to_le_bytes());
    bytes.extend_from_slice(&[0u8; 15]);

    let loader = ImageLoader;
    let mut ctx = load_context("acaciadata");
    let result = loader.load(&bytes, &mut ctx);
    assert!(result.is_err());
}

#[test]
fn image_loader_rejects_unsupported_atex_version() {
    const UNSUPPORTED_VERSION: u32 = ATEX_VERSION + 1;
    let mut bytes = vec![0; ATEX_HEADER_LEN];
    bytes[..4].copy_from_slice(ATEX_MAGIC);
    bytes[4..8].copy_from_slice(&UNSUPPORTED_VERSION.to_le_bytes());

    let mut ctx = load_context("acaciadata");
    let err = ImageLoader
        .load(&bytes, &mut ctx)
        .expect_err("unsupported ATEX versions must be rejected");
    assert!(
        err.to_string()
            .contains(&format!("unsupported ATEX version {UNSUPPORTED_VERSION}"))
    );
}

/// A packed catalog keys an importer's primary output by the *source* file
/// it consumed, so the loader extension is `png` for an imported texture
/// and `spriteatlas` for an atlas page while the bytes are the ATEX the
/// import pipeline transcoded. Both must decode to exactly what the
/// `acaciadata` path yields. The `png` case holds with or without the
/// `codecs` feature: a packed build ships no loose-image decoder at all.
#[test]
fn image_loader_decodes_atex_under_source_file_extensions() {
    let bytes = atex_rgba8_2x2_mips();
    let baked = ImageLoader
        .load(&bytes, &mut load_context("acaciadata"))
        .expect("the baked extension must decode ATEX");

    for extension in ["spriteatlas", "png"] {
        let decoded = ImageLoader
            .load(&bytes, &mut load_context(extension))
            .unwrap_or_else(|error| panic!("ATEX keyed '.{extension}' must decode: {error}"));

        assert_eq!(decoded.width, baked.width, "{extension}");
        assert_eq!(decoded.height, baked.height, "{extension}");
        assert_eq!(decoded.format, baked.format, "{extension}");
        assert_eq!(decoded.data, baked.data, "{extension}");
        assert_eq!(decoded.mips, baked.mips, "{extension}");
        assert!(decoded.is_data_complete(), "{extension}");
    }
}

/// An RGBA8 ATEX header for `width` x `height` with `mip_count` levels and
/// nothing after it.
fn atex_rgba8_header(width: u32, height: u32, mip_count: u32) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(ATEX_MAGIC);
    bytes.extend_from_slice(&ATEX_VERSION.to_le_bytes());
    bytes.extend_from_slice(&width.to_le_bytes());
    bytes.extend_from_slice(&height.to_le_bytes());
    bytes.extend_from_slice(&ImageFormat::Rgba8.stable_id().to_le_bytes());
    bytes.extend_from_slice(&mip_count.to_le_bytes());
    bytes
}

fn atex_load_error(bytes: &[u8]) -> String {
    ImageLoader
        .load(bytes, &mut load_context("acaciadata"))
        .expect_err("the ATEX texture must be refused")
        .to_string()
}

#[test]
fn image_loader_rejects_atex_with_a_zero_dimension() {
    for (width, height) in [(0, 1), (1, 0)] {
        let mut bytes = atex_rgba8_header(width, height, 1);
        bytes.extend_from_slice(&4u32.to_le_bytes());
        bytes.extend_from_slice(&[0u8; 4]);
        let message = atex_load_error(&bytes);
        assert!(
            message.contains("dimensions must be non-zero"),
            "{width}x{height}: {message}"
        );
    }
}

/// A header that ends exactly where a field ends is complete; the error
/// names the first part that is actually missing.
#[test]
fn image_loader_names_the_missing_part_of_a_short_atex() {
    let message = atex_load_error(&atex_rgba8_header(1, 1, 0));
    assert!(message.contains("at least one mip"), "{message}");

    let mut bytes = atex_rgba8_header(1, 1, 1);
    bytes.extend_from_slice(&4u32.to_le_bytes());
    let message = atex_load_error(&bytes);
    assert!(message.contains("mip 0 data is truncated"), "{message}");

    let message = atex_load_error(&bytes[..ATEX_HEADER_LEN + 2]);
    assert!(message.contains("header is truncated"), "{message}");
}

#[test]
fn a_texture_with_a_zero_dimension_is_never_complete() {
    for (width, height) in [(0, 4), (4, 0)] {
        let mut texture = Texture {
            width,
            height,
            format: ImageFormat::Rgba8,
            data: Vec::new(),
            mips: Vec::new(),
        };
        texture.data = vec![0; texture.expected_data_len()];
        assert!(!texture.is_data_complete(), "{width}x{height}");
    }
}

#[test]
fn mip_extents_halve_each_level_and_end_after_the_last() {
    let mip = |width: u32, height: u32| ImageMip {
        width,
        height,
        data: vec![0; ImageFormat::Rgba8.data_len_for_extent(width, height)],
    };
    let texture = Texture {
        width: 8,
        height: 2,
        format: ImageFormat::Rgba8,
        data: vec![0; 64],
        mips: vec![mip(4, 1), mip(2, 1), mip(1, 1)],
    };
    assert!(texture.is_data_complete());
    assert_eq!(texture.mip_level_count(), 4);
    assert_eq!(
        (0..=4).map(|level| texture.mip_extent(level)).collect::<Vec<_>>(),
        vec![Some((8, 2)), Some((4, 1)), Some((2, 1)), Some((1, 1)), None]
    );
    let level = texture.mip_level(2).expect("level 2");
    assert_eq!((level.width, level.height, level.data.len()), (2, 1, 8));
    assert!(texture.mip_level(4).is_none());
}

#[test]
fn every_format_round_trips_through_its_stable_id() {
    let formats = [
        ImageFormat::Rgba8,
        ImageFormat::Bc7,
        ImageFormat::Astc4x4,
        ImageFormat::Etc2,
    ];
    for (id, format) in (0u32..).zip(formats) {
        assert_eq!(format.stable_id(), id);
        assert_eq!(ImageFormat::from_stable_id(id), Some(format));
    }
    assert_eq!(ImageFormat::from_stable_id(4), None);
}

#[test]
fn rows_count_whole_blocks_and_their_bytes() {
    assert_eq!(ImageFormat::Rgba8.bytes_per_row(5), 20);
    assert_eq!(ImageFormat::Rgba8.rows_per_image(3), 3);
    assert_eq!(ImageFormat::Bc7.bytes_per_row(5), 32);
    assert_eq!(ImageFormat::Bc7.rows_per_image(5), 2);
    assert_eq!(ImageFormat::Etc2.rows_per_image(1), 1);
}

#[cfg(feature = "codecs")]
#[test]
fn image_loader_decodes_every_registered_source_extension() {
    let pixel = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(1, 1, image::Rgb([10, 200, 30])));
    let formats = [
        ("png", image::ImageFormat::Png),
        ("jpg", image::ImageFormat::Jpeg),
        ("jpeg", image::ImageFormat::Jpeg),
        ("bmp", image::ImageFormat::Bmp),
        ("tga", image::ImageFormat::Tga),
        ("gif", image::ImageFormat::Gif),
    ];
    for (extension, format) in formats {
        let mut bytes = std::io::Cursor::new(Vec::new());
        pixel.write_to(&mut bytes, format).expect("the pixel encodes");
        let texture = ImageLoader
            .load(bytes.get_ref(), &mut load_context(extension))
            .unwrap_or_else(|error| panic!("a .{extension} image must decode: {error}"));
        assert_eq!((texture.width, texture.height), (1, 1), "{extension}");
        assert_eq!(texture.format, ImageFormat::Rgba8, "{extension}");
        assert!(texture.is_data_complete(), "{extension}");
    }
}

#[test]
fn a_texture_asset_reference_names_an_imported_texture() {
    let id = AssetId::from_stable_name("tests/acacia-image/texture-ref");
    let texture = acacia_core::TextureRef::from(acacia_core::AssetRef::<Texture>::new(id));
    assert_eq!(texture.kind(), Some(acacia_core::TextureKind::Texture));
    assert_eq!(
        acacia_core::engine::texture_ref_parts(texture),
        acacia_core::engine::TextureRefParts::Texture(id)
    );
}

include!("integration.rs");
