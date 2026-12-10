use super::{AstcChannel, TextureAspect, TextureFormat, TextureFormatFamily, TextureSampleClass};

#[derive(Clone, Copy)]
struct ExpectedFormatFacts {
    compressed: bool,
    depth: bool,
    stencil: bool,
    planar: bool,
    sample_class: TextureSampleClass,
    copy_size: Option<u32>,
    attachment_size: Option<u32>,
    attachment_alignment: Option<u32>,
}

/// A colour format whose attachment cost is its texel size, with the given
/// component alignment.
const fn color(sample_class: TextureSampleClass, block_size: u32, alignment: u32) -> ExpectedFormatFacts {
    ExpectedFormatFacts {
        compressed: false,
        depth: false,
        stencil: false,
        planar: false,
        sample_class,
        copy_size: Some(block_size),
        attachment_size: Some(block_size),
        attachment_alignment: Some(alignment),
    }
}

/// A colour format with a 4-byte texel that WebGPU charges 8 bytes as a
/// render target.
const fn widened_color(sample_class: TextureSampleClass, alignment: u32) -> ExpectedFormatFacts {
    ExpectedFormatFacts {
        attachment_size: Some(8),
        ..color(sample_class, 4, alignment)
    }
}

const fn compressed(block_size: u32) -> ExpectedFormatFacts {
    ExpectedFormatFacts {
        compressed: true,
        depth: false,
        stencil: false,
        planar: false,
        sample_class: TextureSampleClass::Float,
        copy_size: Some(block_size),
        attachment_size: None,
        attachment_alignment: None,
    }
}

/// `copy_size` is `None` for a depth aspect whose layout the platform leaves
/// implementation-defined, which makes it ineligible for a copy entirely.
const fn depth(copy_size: Option<u32>, stencil: bool) -> ExpectedFormatFacts {
    ExpectedFormatFacts {
        compressed: false,
        depth: true,
        stencil,
        planar: false,
        sample_class: TextureSampleClass::Depth,
        copy_size,
        attachment_size: None,
        attachment_alignment: None,
    }
}

const fn stencil() -> ExpectedFormatFacts {
    ExpectedFormatFacts {
        compressed: false,
        depth: false,
        stencil: true,
        planar: false,
        sample_class: TextureSampleClass::Uint,
        copy_size: Some(1),
        attachment_size: None,
        attachment_alignment: None,
    }
}

/// A two-plane video format: never an attachment, and no footprint for the
/// whole texel because it copies one plane at a time.
const fn two_plane() -> ExpectedFormatFacts {
    ExpectedFormatFacts {
        compressed: false,
        depth: false,
        stencil: false,
        planar: true,
        sample_class: TextureSampleClass::Float,
        copy_size: None,
        attachment_size: None,
        attachment_alignment: None,
    }
}

fn expected_facts(format: TextureFormat) -> ExpectedFormatFacts {
    use TextureFormat::*;
    use TextureSampleClass::{Float, Sint, Uint};

    match format {
        R8Unorm | R8Snorm => color(Float, 1, 1),
        R8Uint => color(Uint, 1, 1),
        R8Sint => color(Sint, 1, 1),
        R16Uint => color(Uint, 2, 2),
        Rg8Uint => color(Uint, 2, 1),
        R16Sint => color(Sint, 2, 2),
        Rg8Sint => color(Sint, 2, 1),
        R16Unorm | R16Snorm | R16Float => color(Float, 2, 2),
        Rg8Unorm | Rg8Snorm => color(Float, 2, 1),
        R32Uint => color(Uint, 4, 4),
        Rg16Uint => color(Uint, 4, 2),
        Rgba8Uint => color(Uint, 4, 1),
        Rgb10a2Uint => widened_color(Uint, 4),
        R32Sint => color(Sint, 4, 4),
        Rg16Sint => color(Sint, 4, 2),
        Rgba8Sint => color(Sint, 4, 1),
        R32Float => color(Float, 4, 4),
        Rg16Unorm | Rg16Snorm | Rg16Float => color(Float, 4, 2),
        Rgba8Unorm | Rgba8UnormSrgb | Rgba8Snorm | Bgra8Unorm | Bgra8UnormSrgb => widened_color(Float, 1),
        Rgb10a2Unorm | Rg11b10Ufloat => widened_color(Float, 4),
        Rg32Uint => color(Uint, 8, 4),
        Rgba16Uint => color(Uint, 8, 2),
        Rg32Sint => color(Sint, 8, 4),
        Rgba16Sint => color(Sint, 8, 2),
        Rg32Float => color(Float, 8, 4),
        Rgba16Unorm | Rgba16Snorm | Rgba16Float => color(Float, 8, 2),
        Rgba32Uint => color(Uint, 16, 4),
        Rgba32Sint => color(Sint, 16, 4),
        Rgba32Float => color(Float, 16, 4),
        Stencil8 => stencil(),
        Depth16Unorm => depth(Some(2), false),
        Depth24Plus => depth(None, false),
        Depth32Float => depth(Some(4), false),
        Depth24PlusStencil8 => depth(None, true),
        Depth32FloatStencil8 => depth(Some(4), true),
        Bc1RgbaUnorm | Bc1RgbaUnormSrgb | Bc4RUnorm | Bc4RSnorm | Etc2Rgb8Unorm | Etc2Rgb8UnormSrgb
        | Etc2Rgb8A1Unorm | Etc2Rgb8A1UnormSrgb | EacR11Unorm | EacR11Snorm => compressed(8),
        Bc2RgbaUnorm
        | Bc2RgbaUnormSrgb
        | Bc3RgbaUnorm
        | Bc3RgbaUnormSrgb
        | Bc5RgUnorm
        | Bc5RgSnorm
        | Bc6hRgbUfloat
        | Bc6hRgbFloat
        | Bc7RgbaUnorm
        | Bc7RgbaUnormSrgb
        | Etc2Rgba8Unorm
        | Etc2Rgba8UnormSrgb
        | EacRg11Unorm
        | EacRg11Snorm
        | Astc { .. } => compressed(16),
        Nv12 => two_plane(),
    }
}

fn expected_view_family(format: TextureFormat) -> TextureFormatFamily {
    use TextureFormat::*;

    let (linear, srgb) = match format {
        Rgba8Unorm | Rgba8UnormSrgb => (Rgba8Unorm, Some(Rgba8UnormSrgb)),
        Bgra8Unorm | Bgra8UnormSrgb => (Bgra8Unorm, Some(Bgra8UnormSrgb)),
        Bc1RgbaUnorm | Bc1RgbaUnormSrgb => (Bc1RgbaUnorm, Some(Bc1RgbaUnormSrgb)),
        Bc2RgbaUnorm | Bc2RgbaUnormSrgb => (Bc2RgbaUnorm, Some(Bc2RgbaUnormSrgb)),
        Bc3RgbaUnorm | Bc3RgbaUnormSrgb => (Bc3RgbaUnorm, Some(Bc3RgbaUnormSrgb)),
        Bc7RgbaUnorm | Bc7RgbaUnormSrgb => (Bc7RgbaUnorm, Some(Bc7RgbaUnormSrgb)),
        Etc2Rgb8Unorm | Etc2Rgb8UnormSrgb => (Etc2Rgb8Unorm, Some(Etc2Rgb8UnormSrgb)),
        Etc2Rgb8A1Unorm | Etc2Rgb8A1UnormSrgb => (Etc2Rgb8A1Unorm, Some(Etc2Rgb8A1UnormSrgb)),
        Etc2Rgba8Unorm | Etc2Rgba8UnormSrgb => (Etc2Rgba8Unorm, Some(Etc2Rgba8UnormSrgb)),
        Astc {
            block,
            channel: AstcChannel::Unorm | AstcChannel::UnormSrgb,
        } => (
            Astc {
                block,
                channel: AstcChannel::Unorm,
            },
            Some(Astc {
                block,
                channel: AstcChannel::UnormSrgb,
            }),
        ),
        R8Unorm
        | R8Snorm
        | R8Uint
        | R8Sint
        | R16Uint
        | R16Sint
        | R16Unorm
        | R16Snorm
        | R16Float
        | Rg8Unorm
        | Rg8Snorm
        | Rg8Uint
        | Rg8Sint
        | R32Uint
        | R32Sint
        | R32Float
        | Rg16Uint
        | Rg16Sint
        | Rg16Unorm
        | Rg16Snorm
        | Rg16Float
        | Rgba8Snorm
        | Rgba8Uint
        | Rgba8Sint
        | Rgb10a2Uint
        | Rgb10a2Unorm
        | Rg11b10Ufloat
        | Rg32Uint
        | Rg32Sint
        | Rg32Float
        | Rgba16Uint
        | Rgba16Sint
        | Rgba16Unorm
        | Rgba16Snorm
        | Rgba16Float
        | Rgba32Uint
        | Rgba32Sint
        | Rgba32Float
        | Stencil8
        | Depth16Unorm
        | Depth24Plus
        | Depth24PlusStencil8
        | Depth32Float
        | Depth32FloatStencil8
        | Bc4RUnorm
        | Bc4RSnorm
        | Bc5RgUnorm
        | Bc5RgSnorm
        | Bc6hRgbUfloat
        | Bc6hRgbFloat
        | EacR11Unorm
        | EacR11Snorm
        | EacRg11Unorm
        | EacRg11Snorm
        | Astc {
            channel: AstcChannel::Hdr,
            ..
        }
        | Nv12 => (format, None),
    };
    TextureFormatFamily { linear, srgb }
}

fn all_formats() -> Vec<TextureFormat> {
    let mut formats = Vec::new();
    for code in 0..=72 {
        formats.push(TextureFormat::from_stable_code(code).unwrap());
    }
    for code in 0x100..(0x100 + 14 * 3) {
        formats.push(TextureFormat::from_stable_code(code).unwrap());
    }
    formats
}

#[test]
fn format_properties_cover_every_variant_and_aspect() {
    let aspects = [
        TextureAspect::All,
        TextureAspect::StencilOnly,
        TextureAspect::DepthOnly,
        TextureAspect::Plane0,
        TextureAspect::Plane1,
    ];

    for format in all_formats() {
        let expected = expected_facts(format);
        assert_eq!(format.is_compressed(), expected.compressed, "{format:?}");
        assert_eq!(format.has_depth_aspect(), expected.depth, "{format:?}");
        assert_eq!(format.has_stencil_aspect(), expected.stencil, "{format:?}");
        assert_eq!(
            format.color_attachment_bytes_per_sample(),
            expected.attachment_size,
            "{format:?}"
        );
        assert_eq!(
            format.color_attachment_alignment(),
            expected.attachment_alignment,
            "{format:?}"
        );

        for aspect in aspects {
            let supported = match aspect {
                TextureAspect::All => true,
                TextureAspect::StencilOnly => expected.stencil,
                TextureAspect::DepthOnly => expected.depth,
                TextureAspect::Plane0 | TextureAspect::Plane1 => expected.planar,
            };
            let sample_class = match aspect {
                TextureAspect::All => Some(expected.sample_class),
                TextureAspect::StencilOnly => expected.stencil.then_some(TextureSampleClass::Uint),
                TextureAspect::DepthOnly => expected.depth.then_some(TextureSampleClass::Depth),
                TextureAspect::Plane0 | TextureAspect::Plane1 => expected.planar.then_some(TextureSampleClass::Float),
            };
            let copy_size = match aspect {
                TextureAspect::All if expected.depth && expected.stencil => None,
                TextureAspect::All => expected.copy_size,
                TextureAspect::StencilOnly => expected.stencil.then_some(1),
                TextureAspect::DepthOnly => expected.depth.then_some(expected.copy_size).flatten(),
                TextureAspect::Plane0 => expected.planar.then_some(1),
                TextureAspect::Plane1 => expected.planar.then_some(2),
            };

            let whole_format = match aspect {
                TextureAspect::All => true,
                TextureAspect::StencilOnly => expected.stencil && !expected.depth,
                TextureAspect::DepthOnly => expected.depth && !expected.stencil,
                TextureAspect::Plane0 | TextureAspect::Plane1 => false,
            };

            assert_eq!(format.supports_aspect(aspect), supported, "{format:?}");
            assert_eq!(format.aspect_is_whole_format(aspect), whole_format, "{format:?}");
            assert!(
                !whole_format || supported,
                "{format:?} names a whole-format aspect it does not support"
            );
            assert_eq!(format.sample_class(aspect), sample_class, "{format:?}");
            assert_eq!(format.sample_class(aspect).is_none(), !supported, "{format:?}");
            assert_eq!(format.block_copy_size(aspect), copy_size, "{format:?}");

            // A supported aspect always has a copy footprint, with exactly three
            // exceptions: a format whose depth layout the platform leaves
            // implementation-defined, the combined depth-stencil view, which
            // has no single block size, and the whole of a two-plane format,
            // which copies one plane at a time.
            let layout_is_undefined =
                expected.depth && expected.copy_size.is_none() && !matches!(aspect, TextureAspect::StencilOnly);
            let combined_aspect = expected.depth && expected.stencil && matches!(aspect, TextureAspect::All);
            let whole_planes = expected.planar && matches!(aspect, TextureAspect::All);
            assert_eq!(
                format.block_copy_size(aspect).is_none(),
                !supported || layout_is_undefined || combined_aspect || whole_planes,
                "{format:?}"
            );
        }
    }
}

#[test]
fn a_two_plane_format_reads_each_plane_as_its_own_format() {
    let nv12 = TextureFormat::Nv12;

    assert!(nv12.is_multi_planar());
    assert_eq!(nv12.plane_format(TextureAspect::Plane0), Some(TextureFormat::R8Unorm));
    assert_eq!(nv12.plane_format(TextureAspect::Plane1), Some(TextureFormat::Rg8Unorm));
    assert_eq!(nv12.plane_format(TextureAspect::All), None);
    assert_eq!(nv12.plane_subsampling(TextureAspect::Plane0), (1, 1));
    assert_eq!(nv12.plane_subsampling(TextureAspect::Plane1), (2, 2));
    for format in all_formats() {
        if format == nv12 {
            continue;
        }
        assert!(!format.is_multi_planar(), "{format:?}");
        assert_eq!(format.plane_format(TextureAspect::Plane0), None, "{format:?}");
        assert_eq!(format.plane_subsampling(TextureAspect::Plane1), (1, 1), "{format:?}");
    }
}

#[test]
fn view_families_are_exact_and_round_trip() {
    for format in all_formats() {
        let family = format.view_family();
        assert_eq!(family, expected_view_family(format), "{format:?}");
        assert_eq!(family.linear.view_family().linear, family.linear, "{format:?}");
        assert!(!family.linear.is_srgb(), "{format:?}");
        if let Some(srgb) = family.srgb {
            assert!(srgb.is_srgb(), "{format:?}");
            assert_eq!(srgb.view_family().linear, family.linear, "{format:?}");
        }
    }
}

#[test]
fn srgb_pairs_are_not_texture_copy_compatible() {
    // wgpu used to accept a copy between a format and its sRGB twin, matching
    // `remove_srgb_suffix()`; Metal always demanded exact format equality.
    // Metal's rule is the portable one and is now the only one.
    for format in all_formats() {
        let family = format.view_family();
        assert!(format.is_copy_compatible_with(format), "{format:?}");
        let Some(srgb) = family.srgb else {
            continue;
        };
        if srgb == format {
            continue;
        }
        assert!(!format.is_copy_compatible_with(srgb), "{format:?}");
        assert!(!srgb.is_copy_compatible_with(format), "{format:?}");
        assert_eq!(family.linear, format);
    }
}

#[test]
fn depth_buffer_copies_are_direction_dependent() {
    use crate::TextureCopySide::{Destination, Source};

    // Metal allowed a depth plane on either side of a buffer-texture copy so
    // long as its block table produced a footprint; wgpu forbade writing one
    // back for `depth32float`. The direction-dependent set is the portable one.
    assert!(TextureFormat::Depth32Float.supports_buffer_copy(TextureAspect::All, Source));
    assert!(!TextureFormat::Depth32Float.supports_buffer_copy(TextureAspect::All, Destination));
    assert!(TextureFormat::Depth32FloatStencil8.supports_buffer_copy(TextureAspect::DepthOnly, Source));
    assert!(!TextureFormat::Depth32FloatStencil8.supports_buffer_copy(TextureAspect::DepthOnly, Destination));

    // The stencil plane travels in both directions, and so do ordinary colour
    // and depth16 formats.
    for side in [Source, Destination] {
        assert!(TextureFormat::Depth32FloatStencil8.supports_buffer_copy(TextureAspect::StencilOnly, side));
        assert!(TextureFormat::Depth16Unorm.supports_buffer_copy(TextureAspect::All, side));
        assert!(TextureFormat::Rgba8Unorm.supports_buffer_copy(TextureAspect::All, side));
        // An implementation-defined depth layout has no portable footprint at
        // all, so neither direction is copyable.
        assert!(!TextureFormat::Depth24Plus.supports_buffer_copy(TextureAspect::All, side));
        assert!(!TextureFormat::Depth24PlusStencil8.supports_buffer_copy(TextureAspect::DepthOnly, side));
        assert!(TextureFormat::Depth24PlusStencil8.supports_buffer_copy(TextureAspect::StencilOnly, side));
    }
}
