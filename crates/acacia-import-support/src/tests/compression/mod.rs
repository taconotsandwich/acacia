use super::*;

#[test]
fn baked_texture_base_extent_satisfies_its_gpu_format_without_resizing() {
    for format in [
        TextureFormatOverride::Bc,
        TextureFormatOverride::Astc,
        TextureFormatOverride::Etc2,
    ] {
        for (width, height, max_size) in [(26, 26, 64), (13, 9, 64), (1, 1, 64), (52, 52, 64), (64, 64, 26)] {
            let baked = bake_atex_texture(
                vec![255; (width * height * 4) as usize],
                width,
                height,
                AtexBakeOptions {
                    max_size,
                    generate_mips: true,
                    format,
                    premultiply: false,
                    input_space: TextureColorSpace::Srgb,
                },
            )
            .unwrap();
            let pixel_format = u32::from_le_bytes(baked.atex[16..20].try_into().unwrap());
            let (block_w, block_h, _) = compression_block_size(pixel_format).unwrap();
            assert_eq!(baked.width, width.min(max_size));
            assert_eq!(baked.height, height.min(max_size));
            assert_eq!(baked.width % block_w, 0, "{width}x{height}, {format:?}");
            assert_eq!(baked.height % block_h, 0, "{width}x{height}, {format:?}");
            if width == 52 {
                assert_ne!(pixel_format, FORMAT_RGBA8, "aligned images retain compression");
            }
        }
    }
}

#[test]
fn baked_atex_has_the_expected_payload() {
    let baked = bake_atex_texture(
        vec![255, 0, 0, 255],
        1,
        1,
        AtexBakeOptions {
            max_size: 1,
            generate_mips: true,
            format: TextureFormatOverride::Original,
            premultiply: false,
            input_space: acacia_core::TextureColorSpace::Srgb,
        },
    )
    .expect("bake ATEX");

    assert_eq!(&baked.atex[..4], ATEX_MAGIC);
}

#[test]
fn original_format_passes_through() {
    let data = vec![255u8; 16];
    let result = compress_mip(&data, 2, 2, TextureFormatOverride::Original, TextureColorSpace::Srgb).unwrap();
    assert_eq!(result.format, FORMAT_RGBA8);
    assert_eq!(result.data, data);
}

#[test]
fn bc_format_outputs_gpu_blocks() {
    let data = vec![255u8; 4 * 4 * 4];
    let result = compress_mip(&data, 4, 4, TextureFormatOverride::Bc, TextureColorSpace::Srgb).unwrap();
    assert_eq!(result.format, FORMAT_BC7);
    assert_eq!(result.data.len(), 16);
}

/// Build a multi-block RGBA8 tile with sharply varied colours so the BC7
/// encoder exercises its full partition search (modes 1-3/7), not just the
/// trivial single-colour fast path.
fn varied_opaque_rgba(width: u32, height: u32) -> Vec<u8> {
    let mut data = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let pick = (x.wrapping_mul(7).wrapping_add(y.wrapping_mul(13))) % 4;
            let (r, g, b) = match pick {
                0 => (10u8, 200, 30),
                1 => (220, 20, 40),
                2 => (30, 40, 210),
                _ => (240, 230, 10),
            };
            data.extend_from_slice(&[r, g, b, 255]);
        }
    }
    data
}

#[test]
fn bc7_encodes_varied_opaque_tile_without_overrun() {
    // Regression: a multi-block, sharply varied *opaque* tile must encode
    // without the block encoder reading past the input buffer. A 32x32 tile
    // is 8x8 = 64 blocks at 16 bytes each.
    let data = varied_opaque_rgba(32, 32);
    let result = compress_mip(
        &data,
        32,
        32,
        TextureFormatOverride::Bc,
        acacia_core::TextureColorSpace::Srgb,
    )
    .unwrap();
    assert_eq!(result.format, FORMAT_BC7);
    assert_eq!(result.data.len(), 64 * 16);
}

#[test]
fn bc7_encodes_varied_translucent_tile_without_overrun() {
    // Same as above but with per-pixel alpha, exercising the alpha block
    // path in addition to the opaque partition search.
    let mut data = varied_opaque_rgba(32, 32);
    for (i, pixel) in data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        pixel[3] = ((i * 17) % 256) as u8;
    }
    let result = compress_mip(
        &data,
        32,
        32,
        TextureFormatOverride::Bc,
        acacia_core::TextureColorSpace::Srgb,
    )
    .unwrap();
    assert_eq!(result.format, FORMAT_BC7);
    assert_eq!(result.data.len(), 64 * 16);
}

#[test]
fn astc_format_outputs_gpu_blocks() {
    let data = vec![255u8; 4 * 4 * 4];
    let result = compress_mip(
        &data,
        4,
        4,
        TextureFormatOverride::Astc,
        acacia_core::TextureColorSpace::Srgb,
    )
    .unwrap();
    assert_eq!(result.format, FORMAT_ASTC_4X4);
    assert_eq!(result.data.len(), 16);
}

#[test]
fn etc2_format_outputs_gpu_blocks() {
    let data = vec![255u8; 4 * 4 * 4];
    let result = compress_mip(
        &data,
        4,
        4,
        TextureFormatOverride::Etc2,
        acacia_core::TextureColorSpace::Srgb,
    )
    .unwrap();
    assert_eq!(result.format, FORMAT_ETC2);
    assert_eq!(result.data.len(), 16);
}

#[test]
fn standard_desktop_target_uses_bc() {
    let target = ImportTarget::standard("macos", acacia_asset::ImportRole::Client).unwrap();
    assert_eq!(target_texture_format(&target), TextureFormatOverride::Bc);
}

#[test]
fn standard_mobile_target_uses_astc() {
    let target = ImportTarget::standard("android", acacia_asset::ImportRole::Client).unwrap();
    assert_eq!(target_texture_format(&target), TextureFormatOverride::Astc);
}

#[test]
fn standard_web_target_is_uncompressed() {
    let target = ImportTarget::standard("web", acacia_asset::ImportRole::Client).unwrap();
    assert_eq!(target_texture_format(&target), TextureFormatOverride::Original);
}

#[test]
fn srgb_roundtrip_preserves_solid_color() {
    // A solid 50% gray sRGB value must round-trip through linear with
    // small (<= 1) byte error.
    for value in [0u8, 32, 64, 128, 200, 255] {
        let linear = srgb_to_linear(value);
        let back = linear_to_srgb(linear);
        assert!(
            (back as i32 - value as i32).abs() <= 1,
            "value {value} round-tripped to {back}"
        );
    }
}

#[test]
fn linearize_then_encode_preserves_solid_color() {
    // Solid red 200, half-alpha. Linearise -> encode without any
    // mip step must reproduce the original bytes within 1 LSB.
    let src = [200u8, 100, 50, 128];
    let linear = linearize_rgba(&src);
    let bytes = encode_srgb(&linear);
    for (idx, (a, b)) in src.iter().zip(bytes.iter()).enumerate() {
        let diff = (*a as i32 - *b as i32).abs();
        assert!(diff <= 1, "channel {idx} drifted: {a} -> {b}");
    }
}

#[test]
fn premultiply_linear_zero_alpha_clears_rgb() {
    let mut buf = vec![1.0, 0.5, 0.25, 0.0, 0.8, 0.4, 0.2, 1.0];
    premultiply_linear(&mut buf);
    // First pixel zeroed.
    assert_eq!(buf[0], 0.0);
    assert_eq!(buf[1], 0.0);
    assert_eq!(buf[2], 0.0);
    assert_eq!(buf[3], 0.0);
    // Second pixel preserved at full alpha.
    assert!((buf[4] - 0.8).abs() < 1e-5);
    assert!((buf[5] - 0.4).abs() < 1e-5);
    assert!((buf[6] - 0.2).abs() < 1e-5);
    assert!((buf[7] - 1.0).abs() < 1e-5);
}

#[test]
fn premultiply_visible_in_output_bytes() {
    // Red with alpha 128 should encode to ~ (red*128/255, 0, 0, 128).
    let mut buf = vec![255u8, 0, 0, 128];
    premultiply_srgb_bytes(&mut buf);
    // Approximate; rounding allowed.
    assert!(buf[0] < 200 && buf[0] > 100);
    assert_eq!(buf[1], 0);
    assert_eq!(buf[2], 0);
    assert_eq!(buf[3], 128);
}

#[test]
fn resize_linear_halves_average_color() {
    // 2x2 input where two pixels are 1.0 and two are 0.0. Linear
    // downscale to 1x1 must produce 0.5 (the linear average).
    let buf = vec![
        1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0,
    ];
    let out = resize_linear_rgba(&buf, 2, 2, 1, 1);
    assert_eq!(out.len(), 4);
    assert!((out[0] - 0.5).abs() < 1e-5, "got {}", out[0]);
    assert!((out[3] - 1.0).abs() < 1e-5);
}

#[test]
fn alpha_edge_case_halo_free_mips() {
    // 2x2 with one fully-opaque red pixel and three transparent black
    // pixels. After premultiply, the red pixel stays red; transparent
    // pixels are (0, 0, 0, 0). The downscaled colour must be the
    // alpha-weighted average — for premultiplied bytes, that is the
    // simple average. Result: 1/4 of the red (no black halo since
    // transparent contribute 0).
    let src_bytes = [
        255u8, 0, 0, 255, // opaque red
        0, 0, 0, 0, // transparent
        0, 0, 0, 0, // transparent
        0, 0, 0, 0, // transparent
    ];
    let mut linear = linearize_rgba(&src_bytes);
    premultiply_linear(&mut linear);
    let downscaled = resize_linear_rgba(&linear, 2, 2, 1, 1);
    // R channel: ~ 1.0 / 4 = 0.25 in linear (premultiplied).
    // Alpha channel: ~ 1.0 / 4 = 0.25.
    assert!((downscaled[0] - 0.25).abs() < 1e-5, "got R={}", downscaled[0]);
    assert!((downscaled[3] - 0.25).abs() < 1e-5, "got A={}", downscaled[3]);
    // G and B remain zero — no halo bleed-in.
    assert!(downscaled[1].abs() < 1e-5);
    assert!(downscaled[2].abs() < 1e-5);
}

/// Compress `rgba` and decode the blocks the way a GPU samples them, as whole
/// blocks of texels.
fn block_roundtrip(
    rgba: &[u8],
    width: u32,
    height: u32,
    format: TextureFormatOverride,
    space: TextureColorSpace,
) -> Vec<[u8; 4]> {
    use imgio::{AstcBlock, AstcKind, Format};

    let gpu_format = match (format, space) {
        (TextureFormatOverride::Bc, _) => Format::Bc7Unorm,
        (TextureFormatOverride::Astc, TextureColorSpace::Srgb) => Format::Astc(AstcBlock::B4x4, AstcKind::Srgb),
        (TextureFormatOverride::Astc, TextureColorSpace::Linear) => Format::Astc(AstcBlock::B4x4, AstcKind::Unorm),
        (TextureFormatOverride::Etc2, _) => Format::Etc2Rgba,
        (TextureFormatOverride::Original, _) => panic!("RGBA8 has no blocks"),
    };
    let mip = compress_mip(rgba, width, height, format, space).unwrap();
    let texels = imgio::decode_to_buffer(
        gpu_format,
        &mip.data,
        width.next_multiple_of(4),
        height.next_multiple_of(4),
    )
    .unwrap();
    texels.as_chunks::<4>().0.to_vec()
}

/// Peak signal-to-noise ratio in dB of the colour and the alpha channels.
fn psnr(source: &[u8], decoded: &[[u8; 4]]) -> [f64; 2] {
    let source = source.as_chunks::<4>().0;
    assert_eq!(source.len(), decoded.len());
    let ratio = |channels: std::ops::Range<usize>| {
        let samples = (source.len() * channels.len()) as f64;
        let squares: f64 = source
            .iter()
            .zip(decoded)
            .flat_map(|(source, decoded)| {
                channels
                    .clone()
                    .map(|c| f64::from(source[c].abs_diff(decoded[c])).powi(2))
            })
            .sum();
        10.0 * (255.0 * 255.0 * samples / squares).log10()
    };
    [ratio(0..3), ratio(3..4)]
}

fn image_64(texel: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
    (0..64 * 64).flat_map(|i| texel(i % 64, i / 64)).collect()
}

#[test]
fn block_formats_keep_the_source_image() {
    use TextureFormatOverride::{Astc, Bc, Etc2};

    let gradient = image_64(|x, y| [(x * 4) as u8, (y * 4) as u8, ((x + y) * 2) as u8, 255]);
    let fade = image_64(|x, y| [220, (x * 4) as u8, 60, 255 - (y * 3) as u8]);
    let cutout = image_64(|x, y| {
        if (x / 7 + y / 9).is_multiple_of(2) {
            [250, 200, 30, 255]
        } else {
            [0; 4]
        }
    });
    const EXACT: f64 = f64::INFINITY;
    // The least colour and alpha PSNR each format keeps of the three images.
    for (format, floors) in [
        (Bc, [[45.0, EXACT], [52.0, 54.0], [57.0, 52.0]]),
        (Astc, [[44.0, EXACT], [49.0, 51.0], [EXACT, EXACT]]),
        (Etc2, [[46.0, EXACT], [51.0, 51.0], [21.0, 46.0]]),
    ] {
        for space in [TextureColorSpace::Srgb, TextureColorSpace::Linear] {
            for (name, image, floor) in [
                ("gradient", &gradient, floors[0]),
                ("fade", &fade, floors[1]),
                ("cutout", &cutout, floors[2]),
            ] {
                let quality = psnr(image, &block_roundtrip(image, 64, 64, format, space));
                assert!(
                    quality[0] >= floor[0] && quality[1] >= floor[1],
                    "{name} in {format:?} {space:?}: {quality:.2?} dB, at least {floor:?}"
                );
            }
        }
    }
}

/// BC7 can tie the low bit of a block's alpha to its colour, so an opaque
/// texel may decode one level short of opaque and never further.
#[test]
fn opaque_images_stay_opaque_within_one_level() {
    let image = varied_opaque_rgba(32, 32);
    for format in [
        TextureFormatOverride::Bc,
        TextureFormatOverride::Astc,
        TextureFormatOverride::Etc2,
    ] {
        let decoded = block_roundtrip(&image, 32, 32, format, TextureColorSpace::Srgb);
        let least = decoded.iter().map(|texel| texel[3]).min();
        assert!(least >= Some(254), "{format:?}: {least:?}");
    }
}

#[test]
fn partial_edge_blocks_repeat_the_last_texels() {
    const BODY: [u8; 4] = [200, 30, 40, 255];
    const RIGHT: [u8; 4] = [20, 180, 60, 255];
    const BOTTOM: [u8; 4] = [30, 50, 210, 255];
    const CORNER: [u8; 4] = [230, 210, 20, 255];
    let texel = |x: usize, y: usize| match (x / 4, y / 4) {
        (0, 0) => BODY,
        (_, 0) => RIGHT,
        (0, _) => BOTTOM,
        _ => CORNER,
    };
    let source: Vec<u8> = (0..5 * 5).flat_map(|i| texel(i % 5, i / 5)).collect();
    for format in [
        TextureFormatOverride::Bc,
        TextureFormatOverride::Astc,
        TextureFormatOverride::Etc2,
    ] {
        let decoded = block_roundtrip(&source, 5, 5, format, TextureColorSpace::Srgb);
        assert_eq!(decoded.len(), 8 * 8);
        for (i, decoded) in decoded.iter().enumerate() {
            let expected = texel(i % 8, i / 8);
            let error = expected.iter().zip(decoded).map(|(a, b)| a.abs_diff(*b)).max();
            assert!(
                error <= Some(8),
                "{format:?} texel {i}: {decoded:?}, expected {expected:?}"
            );
        }
    }
}

#[test]
fn pad_to_block_alignment_no_op_when_already_aligned() {
    let data = vec![1, 2, 3, 4, 5, 6, 7, 8]; // 2x1 RGBA pixels
    let padded = pad_to_block_alignment(&data, 2, 1, 2, 1);
    assert_eq!(padded, data);
}

#[test]
fn pad_to_block_alignment_replicates_right_edge() {
    // 5x4 RGBA: last column pixel = (90, 91, 92, 93). Padded to 8x4
    // should repeat that pixel across the three padding columns.
    let mut data = vec![0u8; 5 * 4 * 4];
    for y in 0..4 {
        let last = (y * 5 + 4) * 4;
        data[last] = 90;
        data[last + 1] = 91;
        data[last + 2] = 92;
        data[last + 3] = 93;
    }
    let padded = pad_to_block_alignment(&data, 5, 4, 8, 4);
    assert_eq!(padded.len(), 8 * 4 * 4);
    for y in 0..4 {
        for x in 5..8 {
            let off = (y * 8 + x) * 4;
            assert_eq!(&padded[off..off + 4], &[90, 91, 92, 93], "y={y} x={x}");
        }
    }
}

#[test]
fn pad_to_block_alignment_replicates_bottom_edge() {
    // 4x5 RGBA: last row replicated across 3 padding rows up to 4x8.
    let mut data = vec![0u8; 4 * 5 * 4];
    for x in 0..4 {
        let off = (4 * 4 + x) * 4; // y = 4 (last row)
        data[off] = 10;
        data[off + 1] = 20;
        data[off + 2] = 30;
        data[off + 3] = 40;
    }
    let padded = pad_to_block_alignment(&data, 4, 5, 4, 8);
    assert_eq!(padded.len(), 4 * 8 * 4);
    for y in 5..8 {
        for x in 0..4 {
            let off = (y * 4 + x) * 4;
            assert_eq!(&padded[off..off + 4], &[10, 20, 30, 40], "y={y} x={x}");
        }
    }
}

#[test]
fn bc_format_handles_non_multiple_of_four_dims() {
    // Regression: large flare-game tileset mip levels routinely arrive
    // here with dimensions like 1090x2766 or 5x5. Prior to the padding
    // fix, the block encoder dereferenced past the input buffer and
    // SIGSEGV'd. This exercises the smallest non-aligned case.
    let data = vec![255u8; 5 * 5 * 4];
    let result = compress_mip(&data, 5, 5, TextureFormatOverride::Bc, TextureColorSpace::Srgb).unwrap();
    assert_eq!(result.format, FORMAT_BC7);
    // 5x5 rounds up to 2x2 = 4 BC7 blocks, 16 bytes each.
    assert_eq!(result.data.len(), 4 * 16);
}

#[test]
fn bc_format_handles_tall_unaligned_mip() {
    // The exact mip-1 shape that crashed acacia-flare's grassland
    // composite (1090x2766) is too big for unit tests, but the same
    // block-alignment math applies to 6x10: rounds up to 8x12 = 6
    // blocks total.
    let data = vec![128u8; 6 * 10 * 4];
    let result = compress_mip(&data, 6, 10, TextureFormatOverride::Bc, TextureColorSpace::Srgb).unwrap();
    assert_eq!(result.format, FORMAT_BC7);
    assert_eq!(result.data.len(), 6 * 16);
}

/// The mip levels of an ATEX container, base level first.
fn atex_mips(atex: &[u8]) -> Vec<&[u8]> {
    let mip_count = u32::from_le_bytes(atex[20..24].try_into().unwrap());
    let mut mips = Vec::new();
    let mut offset = 24;
    for _ in 0..mip_count {
        let len = u32::from_le_bytes(atex[offset..offset + 4].try_into().unwrap()) as usize;
        mips.push(&atex[offset + 4..offset + 4 + len]);
        offset += 4 + len;
    }
    mips
}

/// One opaque white texel among three transparent black ones.
const WHITE_CORNER: [u8; 16] = [255, 255, 255, 255, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

fn bake_white_corner(max_size: u32, premultiply: bool) -> BakedTexture {
    bake_atex_texture(
        WHITE_CORNER.to_vec(),
        2,
        2,
        AtexBakeOptions {
            max_size,
            generate_mips: true,
            format: TextureFormatOverride::Original,
            premultiply,
            input_space: acacia_core::TextureColorSpace::Srgb,
        },
    )
    .expect("bake white corner")
}

#[test]
fn straight_bakes_keep_every_source_byte_at_the_base_level() {
    let pixels = vec![
        255, 255, 255, 192, 255, 255, 255, 95, 200, 100, 50, 128, 0, 0, 0, 0, //
        10, 200, 30, 255, 255, 255, 255, 247, 255, 255, 255, 0, 37, 180, 220, 1,
    ];
    let baked = bake_atex_texture(
        pixels.clone(),
        4,
        2,
        AtexBakeOptions {
            max_size: 4_096,
            generate_mips: true,
            format: TextureFormatOverride::Original,
            premultiply: false,
            input_space: acacia_core::TextureColorSpace::Srgb,
        },
    )
    .expect("bake straight texture");

    assert_eq!(atex_mips(&baked.atex)[0], pixels.as_slice());
    assert_eq!(baked.rgba, pixels);
}

#[test]
fn straight_mips_keep_the_colour_of_covered_texels() {
    let baked = bake_white_corner(4_096, false);
    let mips = atex_mips(&baked.atex);

    assert_eq!(mips.len(), 2);
    assert_eq!(mips[0], WHITE_CORNER.as_slice());
    assert_eq!(mips[1], [255, 255, 255, 64].as_slice());
}

#[test]
fn straight_downscales_keep_the_colour_of_covered_texels() {
    let baked = bake_white_corner(1, false);

    assert_eq!((baked.width, baked.height), (1, 1));
    assert_eq!(baked.rgba, [255, 255, 255, 64]);
    assert_eq!(atex_mips(&baked.atex), [[255, 255, 255, 64].as_slice()]);
}

#[test]
fn premultiplied_mips_average_the_weighted_colour() {
    let baked = bake_white_corner(4_096, true);

    assert_eq!(atex_mips(&baked.atex)[1], [137, 137, 137, 64].as_slice());
}

#[test]
fn baked_extent_fits_the_longest_edge_to_the_size_cap() {
    assert_eq!(baked_extent(13, 10, 4_096), (13, 10));
    assert_eq!(baked_extent(8_000, 4_000, 4_096), (4_096, 2_048));
    assert_eq!(baked_extent(4, 4, 2), (2, 2));
    assert_eq!(baked_extent(1, 300, 100), (1, 100));
}

#[test]
fn block_formats_apply_only_to_whole_block_extents() {
    use TextureFormatOverride::{Astc, Bc, Etc2, Original};

    assert_eq!(storable_texture_format(Bc, 16, 12), Bc);
    assert_eq!(storable_texture_format(Astc, 64, 64), Astc);
    assert_eq!(storable_texture_format(Etc2, 8, 4), Etc2);
    assert_eq!(storable_texture_format(Bc, 13, 10), Original);
    assert_eq!(storable_texture_format(Bc, 16, 10), Original);
    assert_eq!(storable_texture_format(Astc, 2, 2), Original);
    assert_eq!(storable_texture_format(Original, 13, 10), Original);
}
