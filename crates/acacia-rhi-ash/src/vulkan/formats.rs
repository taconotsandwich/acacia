use acacia_rhi::{
    AstcBlock, AstcChannel, GraphicsFeatures, TextureAspect, TextureFormat, TextureFormatCapabilities,
    TextureFormatFeatures, TextureSampleClass, TextureUsages,
};
use ash::vk;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct FormatProbeOptions {
    pub texture_compression_bc: bool,
    pub texture_compression_etc2: bool,
    pub texture_compression_astc_ldr: bool,
    pub depth_stencil_resolve: bool,
}

pub(crate) struct FormatProbeResult {
    pub capabilities: Vec<TextureFormatCapabilities>,
    pub float32_filterable: bool,
    pub texture_format_16bit_norm: bool,
}

pub(crate) fn vulkan_format_candidates(format: TextureFormat) -> &'static [vk::Format] {
    use TextureFormat as F;

    match format {
        F::R8Unorm => &[vk::Format::R8_UNORM],
        F::R8Snorm => &[vk::Format::R8_SNORM],
        F::R8Uint => &[vk::Format::R8_UINT],
        F::R8Sint => &[vk::Format::R8_SINT],
        F::R16Uint => &[vk::Format::R16_UINT],
        F::R16Sint => &[vk::Format::R16_SINT],
        F::R16Unorm => &[vk::Format::R16_UNORM],
        F::R16Snorm => &[vk::Format::R16_SNORM],
        F::R16Float => &[vk::Format::R16_SFLOAT],
        F::Rg8Unorm => &[vk::Format::R8G8_UNORM],
        F::Rg8Snorm => &[vk::Format::R8G8_SNORM],
        F::Rg8Uint => &[vk::Format::R8G8_UINT],
        F::Rg8Sint => &[vk::Format::R8G8_SINT],
        F::R32Uint => &[vk::Format::R32_UINT],
        F::R32Sint => &[vk::Format::R32_SINT],
        F::R32Float => &[vk::Format::R32_SFLOAT],
        F::Rg16Uint => &[vk::Format::R16G16_UINT],
        F::Rg16Sint => &[vk::Format::R16G16_SINT],
        F::Rg16Unorm => &[vk::Format::R16G16_UNORM],
        F::Rg16Snorm => &[vk::Format::R16G16_SNORM],
        F::Rg16Float => &[vk::Format::R16G16_SFLOAT],
        F::Rgba8Unorm => &[vk::Format::R8G8B8A8_UNORM],
        F::Rgba8UnormSrgb => &[vk::Format::R8G8B8A8_SRGB],
        F::Rgba8Snorm => &[vk::Format::R8G8B8A8_SNORM],
        F::Rgba8Uint => &[vk::Format::R8G8B8A8_UINT],
        F::Rgba8Sint => &[vk::Format::R8G8B8A8_SINT],
        F::Bgra8Unorm => &[vk::Format::B8G8R8A8_UNORM],
        F::Bgra8UnormSrgb => &[vk::Format::B8G8R8A8_SRGB],
        F::Rgb10a2Uint => &[vk::Format::A2B10G10R10_UINT_PACK32],
        F::Rgb10a2Unorm => &[vk::Format::A2B10G10R10_UNORM_PACK32],
        F::Rg11b10Ufloat => &[vk::Format::B10G11R11_UFLOAT_PACK32],
        F::Rg32Uint => &[vk::Format::R32G32_UINT],
        F::Rg32Sint => &[vk::Format::R32G32_SINT],
        F::Rg32Float => &[vk::Format::R32G32_SFLOAT],
        F::Rgba16Uint => &[vk::Format::R16G16B16A16_UINT],
        F::Rgba16Sint => &[vk::Format::R16G16B16A16_SINT],
        F::Rgba16Unorm => &[vk::Format::R16G16B16A16_UNORM],
        F::Rgba16Snorm => &[vk::Format::R16G16B16A16_SNORM],
        F::Rgba16Float => &[vk::Format::R16G16B16A16_SFLOAT],
        F::Rgba32Uint => &[vk::Format::R32G32B32A32_UINT],
        F::Rgba32Sint => &[vk::Format::R32G32B32A32_SINT],
        F::Rgba32Float => &[vk::Format::R32G32B32A32_SFLOAT],
        F::Stencil8 => &[vk::Format::S8_UINT],
        F::Depth16Unorm => &[vk::Format::D16_UNORM],
        F::Depth24Plus => &[vk::Format::X8_D24_UNORM_PACK32, vk::Format::D32_SFLOAT],
        F::Depth24PlusStencil8 => &[vk::Format::D24_UNORM_S8_UINT, vk::Format::D32_SFLOAT_S8_UINT],
        F::Depth32Float => &[vk::Format::D32_SFLOAT],
        F::Depth32FloatStencil8 => &[vk::Format::D32_SFLOAT_S8_UINT],
        F::Bc1RgbaUnorm => &[vk::Format::BC1_RGBA_UNORM_BLOCK],
        F::Bc1RgbaUnormSrgb => &[vk::Format::BC1_RGBA_SRGB_BLOCK],
        F::Bc2RgbaUnorm => &[vk::Format::BC2_UNORM_BLOCK],
        F::Bc2RgbaUnormSrgb => &[vk::Format::BC2_SRGB_BLOCK],
        F::Bc3RgbaUnorm => &[vk::Format::BC3_UNORM_BLOCK],
        F::Bc3RgbaUnormSrgb => &[vk::Format::BC3_SRGB_BLOCK],
        F::Bc4RUnorm => &[vk::Format::BC4_UNORM_BLOCK],
        F::Bc4RSnorm => &[vk::Format::BC4_SNORM_BLOCK],
        F::Bc5RgUnorm => &[vk::Format::BC5_UNORM_BLOCK],
        F::Bc5RgSnorm => &[vk::Format::BC5_SNORM_BLOCK],
        F::Bc6hRgbUfloat => &[vk::Format::BC6H_UFLOAT_BLOCK],
        F::Bc6hRgbFloat => &[vk::Format::BC6H_SFLOAT_BLOCK],
        F::Bc7RgbaUnorm => &[vk::Format::BC7_UNORM_BLOCK],
        F::Bc7RgbaUnormSrgb => &[vk::Format::BC7_SRGB_BLOCK],
        F::Etc2Rgb8Unorm => &[vk::Format::ETC2_R8G8B8_UNORM_BLOCK],
        F::Etc2Rgb8UnormSrgb => &[vk::Format::ETC2_R8G8B8_SRGB_BLOCK],
        F::Etc2Rgb8A1Unorm => &[vk::Format::ETC2_R8G8B8A1_UNORM_BLOCK],
        F::Etc2Rgb8A1UnormSrgb => &[vk::Format::ETC2_R8G8B8A1_SRGB_BLOCK],
        F::Etc2Rgba8Unorm => &[vk::Format::ETC2_R8G8B8A8_UNORM_BLOCK],
        F::Etc2Rgba8UnormSrgb => &[vk::Format::ETC2_R8G8B8A8_SRGB_BLOCK],
        F::EacR11Unorm => &[vk::Format::EAC_R11_UNORM_BLOCK],
        F::EacR11Snorm => &[vk::Format::EAC_R11_SNORM_BLOCK],
        F::EacRg11Unorm => &[vk::Format::EAC_R11G11_UNORM_BLOCK],
        F::EacRg11Snorm => &[vk::Format::EAC_R11G11_SNORM_BLOCK],
        F::Astc { block, channel } => astc_format_candidate(block, channel),
        F::Nv12 => &[vk::Format::G8_B8R8_2PLANE_420_UNORM],
    }
}

pub(crate) fn native_texture_format(
    format: TextureFormat,
    mut properties_for: impl FnMut(vk::Format) -> vk::FormatProperties,
) -> Option<vk::Format> {
    let probed = vulkan_format_candidates(format)
        .iter()
        .copied()
        .map(|candidate| (candidate, properties_for(candidate)))
        .collect::<Vec<_>>();
    pick_vulkan_format(format, &probed).map(|(format, _)| format)
}

fn astc_format_candidate(block: AstcBlock, channel: AstcChannel) -> &'static [vk::Format] {
    use AstcBlock as B;
    use AstcChannel as C;

    match (block, channel) {
        (B::B4x4, C::Unorm) => &[vk::Format::ASTC_4X4_UNORM_BLOCK],
        (B::B4x4, C::UnormSrgb) => &[vk::Format::ASTC_4X4_SRGB_BLOCK],
        (B::B4x4, C::Hdr) => &[vk::Format::ASTC_4X4_SFLOAT_BLOCK_EXT],
        (B::B5x4, C::Unorm) => &[vk::Format::ASTC_5X4_UNORM_BLOCK],
        (B::B5x4, C::UnormSrgb) => &[vk::Format::ASTC_5X4_SRGB_BLOCK],
        (B::B5x4, C::Hdr) => &[vk::Format::ASTC_5X4_SFLOAT_BLOCK_EXT],
        (B::B5x5, C::Unorm) => &[vk::Format::ASTC_5X5_UNORM_BLOCK],
        (B::B5x5, C::UnormSrgb) => &[vk::Format::ASTC_5X5_SRGB_BLOCK],
        (B::B5x5, C::Hdr) => &[vk::Format::ASTC_5X5_SFLOAT_BLOCK_EXT],
        (B::B6x5, C::Unorm) => &[vk::Format::ASTC_6X5_UNORM_BLOCK],
        (B::B6x5, C::UnormSrgb) => &[vk::Format::ASTC_6X5_SRGB_BLOCK],
        (B::B6x5, C::Hdr) => &[vk::Format::ASTC_6X5_SFLOAT_BLOCK_EXT],
        (B::B6x6, C::Unorm) => &[vk::Format::ASTC_6X6_UNORM_BLOCK],
        (B::B6x6, C::UnormSrgb) => &[vk::Format::ASTC_6X6_SRGB_BLOCK],
        (B::B6x6, C::Hdr) => &[vk::Format::ASTC_6X6_SFLOAT_BLOCK_EXT],
        (B::B8x5, C::Unorm) => &[vk::Format::ASTC_8X5_UNORM_BLOCK],
        (B::B8x5, C::UnormSrgb) => &[vk::Format::ASTC_8X5_SRGB_BLOCK],
        (B::B8x5, C::Hdr) => &[vk::Format::ASTC_8X5_SFLOAT_BLOCK_EXT],
        (B::B8x6, C::Unorm) => &[vk::Format::ASTC_8X6_UNORM_BLOCK],
        (B::B8x6, C::UnormSrgb) => &[vk::Format::ASTC_8X6_SRGB_BLOCK],
        (B::B8x6, C::Hdr) => &[vk::Format::ASTC_8X6_SFLOAT_BLOCK_EXT],
        (B::B8x8, C::Unorm) => &[vk::Format::ASTC_8X8_UNORM_BLOCK],
        (B::B8x8, C::UnormSrgb) => &[vk::Format::ASTC_8X8_SRGB_BLOCK],
        (B::B8x8, C::Hdr) => &[vk::Format::ASTC_8X8_SFLOAT_BLOCK_EXT],
        (B::B10x5, C::Unorm) => &[vk::Format::ASTC_10X5_UNORM_BLOCK],
        (B::B10x5, C::UnormSrgb) => &[vk::Format::ASTC_10X5_SRGB_BLOCK],
        (B::B10x5, C::Hdr) => &[vk::Format::ASTC_10X5_SFLOAT_BLOCK_EXT],
        (B::B10x6, C::Unorm) => &[vk::Format::ASTC_10X6_UNORM_BLOCK],
        (B::B10x6, C::UnormSrgb) => &[vk::Format::ASTC_10X6_SRGB_BLOCK],
        (B::B10x6, C::Hdr) => &[vk::Format::ASTC_10X6_SFLOAT_BLOCK_EXT],
        (B::B10x8, C::Unorm) => &[vk::Format::ASTC_10X8_UNORM_BLOCK],
        (B::B10x8, C::UnormSrgb) => &[vk::Format::ASTC_10X8_SRGB_BLOCK],
        (B::B10x8, C::Hdr) => &[vk::Format::ASTC_10X8_SFLOAT_BLOCK_EXT],
        (B::B10x10, C::Unorm) => &[vk::Format::ASTC_10X10_UNORM_BLOCK],
        (B::B10x10, C::UnormSrgb) => &[vk::Format::ASTC_10X10_SRGB_BLOCK],
        (B::B10x10, C::Hdr) => &[vk::Format::ASTC_10X10_SFLOAT_BLOCK_EXT],
        (B::B12x10, C::Unorm) => &[vk::Format::ASTC_12X10_UNORM_BLOCK],
        (B::B12x10, C::UnormSrgb) => &[vk::Format::ASTC_12X10_SRGB_BLOCK],
        (B::B12x10, C::Hdr) => &[vk::Format::ASTC_12X10_SFLOAT_BLOCK_EXT],
        (B::B12x12, C::Unorm) => &[vk::Format::ASTC_12X12_UNORM_BLOCK],
        (B::B12x12, C::UnormSrgb) => &[vk::Format::ASTC_12X12_SRGB_BLOCK],
        (B::B12x12, C::Hdr) => &[vk::Format::ASTC_12X12_SFLOAT_BLOCK_EXT],
    }
}

pub(crate) fn pick_vulkan_format(
    format: TextureFormat,
    probed: &[(vk::Format, vk::FormatProperties)],
) -> Option<(vk::Format, vk::FormatProperties)> {
    let requires_depth_attachment = matches!(format, TextureFormat::Depth24Plus | TextureFormat::Depth24PlusStencil8);
    if requires_depth_attachment {
        probed.iter().copied().find(|(_, properties)| {
            properties
                .optimal_tiling_features
                .contains(vk::FormatFeatureFlags::DEPTH_STENCIL_ATTACHMENT)
        })
    } else {
        let primary = vulkan_format_candidates(format)[0];
        probed.iter().copied().find(|(candidate, _)| *candidate == primary)
    }
}

pub(crate) fn probe_format_capabilities(
    options: FormatProbeOptions,
    limits: &vk::PhysicalDeviceLimits,
    mut properties_for: impl FnMut(vk::Format) -> vk::FormatProperties,
) -> FormatProbeResult {
    let mut capabilities = Vec::new();
    for format in all_texture_formats() {
        if !compression_is_enabled(format, options) {
            continue;
        }
        let probed: Vec<_> = vulkan_format_candidates(format)
            .iter()
            .copied()
            .map(|candidate| (candidate, properties_for(candidate)))
            .collect();
        let Some((_, properties)) = pick_vulkan_format(format, &probed) else {
            continue;
        };
        let capability = format_capability(format, properties, limits, options);
        if !capability.allowed_usages.is_empty() {
            capabilities.push(capability);
        }
    }
    capabilities.sort_by_key(|capability| capability.format);

    let float32_filterable = formats_all_support(
        &capabilities,
        &[
            TextureFormat::R32Float,
            TextureFormat::Rg32Float,
            TextureFormat::Rgba32Float,
        ],
        |capability| capability.features.contains(TextureFormatFeatures::FILTERABLE),
    );
    let texture_format_16bit_norm = formats_all_support(
        &capabilities,
        &[
            TextureFormat::R16Unorm,
            TextureFormat::Rg16Unorm,
            TextureFormat::Rgba16Unorm,
            TextureFormat::R16Snorm,
            TextureFormat::Rg16Snorm,
            TextureFormat::Rgba16Snorm,
        ],
        |capability| capability.allowed_usages.contains(TextureUsages::TEXTURE_BINDING),
    );

    FormatProbeResult {
        capabilities,
        float32_filterable,
        texture_format_16bit_norm,
    }
}

fn format_capability(
    format: TextureFormat,
    properties: vk::FormatProperties,
    limits: &vk::PhysicalDeviceLimits,
    options: FormatProbeOptions,
) -> TextureFormatCapabilities {
    let native = properties.optimal_tiling_features;
    let mut allowed_usages = TextureUsages::empty();
    let mut features = TextureFormatFeatures::empty();

    if native.contains(vk::FormatFeatureFlags::SAMPLED_IMAGE) {
        allowed_usages |= TextureUsages::TEXTURE_BINDING;
    }
    if native.contains(vk::FormatFeatureFlags::SAMPLED_IMAGE_FILTER_LINEAR) {
        features |= TextureFormatFeatures::FILTERABLE;
    }
    if native.contains(vk::FormatFeatureFlags::STORAGE_IMAGE) {
        allowed_usages |= TextureUsages::STORAGE_BINDING;
        features |= TextureFormatFeatures::STORAGE_READ_ONLY
            | TextureFormatFeatures::STORAGE_WRITE_ONLY
            | TextureFormatFeatures::STORAGE_READ_WRITE;
    }
    if native.contains(vk::FormatFeatureFlags::STORAGE_IMAGE_ATOMIC) {
        features |= TextureFormatFeatures::STORAGE_ATOMIC;
    }
    if native.intersects(vk::FormatFeatureFlags::COLOR_ATTACHMENT | vk::FormatFeatureFlags::DEPTH_STENCIL_ATTACHMENT) {
        allowed_usages |= TextureUsages::RENDER_ATTACHMENT;
    }
    if native.contains(vk::FormatFeatureFlags::COLOR_ATTACHMENT_BLEND) {
        features |= TextureFormatFeatures::BLENDABLE;
    }
    if native.contains(vk::FormatFeatureFlags::TRANSFER_SRC) {
        allowed_usages |= TextureUsages::COPY_SRC;
    }
    if native.contains(vk::FormatFeatureFlags::TRANSFER_DST) {
        allowed_usages |= TextureUsages::COPY_DST;
    }
    if format.is_compressed() {
        features |= TextureFormatFeatures::COMPRESSED;
    }
    if format.is_multi_planar() {
        // A multi-planar image is written by a decoder or a plane copy and
        // read through plane views; acacia-rhi has no planar attachment or
        // storage binding to offer whatever else the driver reports.
        for usage in [TextureUsages::RENDER_ATTACHMENT, TextureUsages::STORAGE_BINDING] {
            allowed_usages.remove(usage);
        }
        for feature in [
            TextureFormatFeatures::STORAGE_READ_ONLY,
            TextureFormatFeatures::STORAGE_WRITE_ONLY,
            TextureFormatFeatures::STORAGE_READ_WRITE,
            TextureFormatFeatures::STORAGE_ATOMIC,
            TextureFormatFeatures::BLENDABLE,
        ] {
            features.remove(feature);
        }
    }

    if allowed_usages.contains(TextureUsages::RENDER_ATTACHMENT) {
        let sample_counts = attachment_sample_counts(format, limits);
        add_multisample_features(&mut features, sample_counts);
        let multisampled = features.intersects(
            TextureFormatFeatures::MULTISAMPLE_X2
                | TextureFormatFeatures::MULTISAMPLE_X4
                | TextureFormatFeatures::MULTISAMPLE_X8
                | TextureFormatFeatures::MULTISAMPLE_X16,
        );
        let depth_or_stencil = format.has_depth_aspect() || format.has_stencil_aspect();
        if multisampled && !is_integer_color(format) && (!depth_or_stencil || options.depth_stencil_resolve) {
            features |= TextureFormatFeatures::MULTISAMPLE_RESOLVE;
        }
    }

    TextureFormatCapabilities {
        format,
        allowed_usages,
        features,
    }
}

fn is_integer_color(format: TextureFormat) -> bool {
    !format.is_depth_stencil()
        && matches!(
            format.sample_class(TextureAspect::All),
            Some(TextureSampleClass::Uint | TextureSampleClass::Sint)
        )
}

fn attachment_sample_counts(format: TextureFormat, limits: &vk::PhysicalDeviceLimits) -> vk::SampleCountFlags {
    let depth = format.has_depth_aspect();
    let stencil = format.has_stencil_aspect();
    let mut counts = if depth {
        limits.framebuffer_depth_sample_counts & limits.sampled_image_depth_sample_counts
    } else if stencil {
        limits.framebuffer_stencil_sample_counts & limits.sampled_image_stencil_sample_counts
    } else if is_integer_color(format) {
        limits.framebuffer_color_sample_counts & limits.sampled_image_integer_sample_counts
    } else {
        limits.framebuffer_color_sample_counts & limits.sampled_image_color_sample_counts
    };
    if depth && stencil {
        counts &= limits.framebuffer_stencil_sample_counts & limits.sampled_image_stencil_sample_counts;
    }
    counts
}

fn add_multisample_features(features: &mut TextureFormatFeatures, sample_counts: vk::SampleCountFlags) {
    for (native, rhi) in [
        (vk::SampleCountFlags::TYPE_2, TextureFormatFeatures::MULTISAMPLE_X2),
        (vk::SampleCountFlags::TYPE_4, TextureFormatFeatures::MULTISAMPLE_X4),
        (vk::SampleCountFlags::TYPE_8, TextureFormatFeatures::MULTISAMPLE_X8),
        (vk::SampleCountFlags::TYPE_16, TextureFormatFeatures::MULTISAMPLE_X16),
    ] {
        if sample_counts.contains(native) {
            *features |= rhi;
        }
    }
}

fn formats_all_support(
    capabilities: &[TextureFormatCapabilities],
    required: &[TextureFormat],
    predicate: impl Fn(&TextureFormatCapabilities) -> bool,
) -> bool {
    required.iter().all(|format| {
        capabilities
            .iter()
            .find(|capability| capability.format == *format)
            .is_some_and(&predicate)
    })
}

fn compression_is_enabled(format: TextureFormat, options: FormatProbeOptions) -> bool {
    // ASTC HDR additionally needs VK_EXT_texture_compression_astc_hdr and its
    // feature bit. Keep it out of the probe until that path is negotiated.
    if matches!(
        format,
        TextureFormat::Astc {
            channel: AstcChannel::Hdr,
            ..
        }
    ) {
        false
    } else if is_bc(format) {
        options.texture_compression_bc
    } else if is_etc2_or_eac(format) {
        options.texture_compression_etc2
    } else if matches!(format, TextureFormat::Astc { .. }) {
        options.texture_compression_astc_ldr
    } else {
        true
    }
}

pub(crate) fn required_compression_feature(format: TextureFormat) -> Option<GraphicsFeatures> {
    if is_bc(format) {
        Some(GraphicsFeatures::TEXTURE_COMPRESSION_BC)
    } else if is_etc2_or_eac(format) {
        Some(GraphicsFeatures::TEXTURE_COMPRESSION_ETC2)
    } else if matches!(format, TextureFormat::Astc { .. }) {
        Some(GraphicsFeatures::TEXTURE_COMPRESSION_ASTC)
    } else {
        None
    }
}

fn is_bc(format: TextureFormat) -> bool {
    matches!(
        format,
        TextureFormat::Bc1RgbaUnorm
            | TextureFormat::Bc1RgbaUnormSrgb
            | TextureFormat::Bc2RgbaUnorm
            | TextureFormat::Bc2RgbaUnormSrgb
            | TextureFormat::Bc3RgbaUnorm
            | TextureFormat::Bc3RgbaUnormSrgb
            | TextureFormat::Bc4RUnorm
            | TextureFormat::Bc4RSnorm
            | TextureFormat::Bc5RgUnorm
            | TextureFormat::Bc5RgSnorm
            | TextureFormat::Bc6hRgbUfloat
            | TextureFormat::Bc6hRgbFloat
            | TextureFormat::Bc7RgbaUnorm
            | TextureFormat::Bc7RgbaUnormSrgb
    )
}

fn is_etc2_or_eac(format: TextureFormat) -> bool {
    matches!(
        format,
        TextureFormat::Etc2Rgb8Unorm
            | TextureFormat::Etc2Rgb8UnormSrgb
            | TextureFormat::Etc2Rgb8A1Unorm
            | TextureFormat::Etc2Rgb8A1UnormSrgb
            | TextureFormat::Etc2Rgba8Unorm
            | TextureFormat::Etc2Rgba8UnormSrgb
            | TextureFormat::EacR11Unorm
            | TextureFormat::EacR11Snorm
            | TextureFormat::EacRg11Unorm
            | TextureFormat::EacRg11Snorm
    )
}

pub(crate) fn all_texture_formats() -> Vec<TextureFormat> {
    let mut formats = NAMED_TEXTURE_FORMATS.to_vec();
    for block in ASTC_BLOCKS {
        for channel in ASTC_CHANNELS {
            formats.push(TextureFormat::Astc { block, channel });
        }
    }
    formats
}

const ASTC_BLOCKS: [AstcBlock; 14] = [
    AstcBlock::B4x4,
    AstcBlock::B5x4,
    AstcBlock::B5x5,
    AstcBlock::B6x5,
    AstcBlock::B6x6,
    AstcBlock::B8x5,
    AstcBlock::B8x6,
    AstcBlock::B8x8,
    AstcBlock::B10x5,
    AstcBlock::B10x6,
    AstcBlock::B10x8,
    AstcBlock::B10x10,
    AstcBlock::B12x10,
    AstcBlock::B12x12,
];

const ASTC_CHANNELS: [AstcChannel; 3] = [AstcChannel::Unorm, AstcChannel::UnormSrgb, AstcChannel::Hdr];

const NAMED_TEXTURE_FORMATS: [TextureFormat; 73] = [
    TextureFormat::R8Unorm,
    TextureFormat::R8Snorm,
    TextureFormat::R8Uint,
    TextureFormat::R8Sint,
    TextureFormat::R16Uint,
    TextureFormat::R16Sint,
    TextureFormat::R16Unorm,
    TextureFormat::R16Snorm,
    TextureFormat::R16Float,
    TextureFormat::Rg8Unorm,
    TextureFormat::Rg8Snorm,
    TextureFormat::Rg8Uint,
    TextureFormat::Rg8Sint,
    TextureFormat::R32Uint,
    TextureFormat::R32Sint,
    TextureFormat::R32Float,
    TextureFormat::Rg16Uint,
    TextureFormat::Rg16Sint,
    TextureFormat::Rg16Unorm,
    TextureFormat::Rg16Snorm,
    TextureFormat::Rg16Float,
    TextureFormat::Rgba8Unorm,
    TextureFormat::Rgba8UnormSrgb,
    TextureFormat::Rgba8Snorm,
    TextureFormat::Rgba8Uint,
    TextureFormat::Rgba8Sint,
    TextureFormat::Bgra8Unorm,
    TextureFormat::Bgra8UnormSrgb,
    TextureFormat::Rgb10a2Uint,
    TextureFormat::Rgb10a2Unorm,
    TextureFormat::Rg11b10Ufloat,
    TextureFormat::Rg32Uint,
    TextureFormat::Rg32Sint,
    TextureFormat::Rg32Float,
    TextureFormat::Rgba16Uint,
    TextureFormat::Rgba16Sint,
    TextureFormat::Rgba16Unorm,
    TextureFormat::Rgba16Snorm,
    TextureFormat::Rgba16Float,
    TextureFormat::Rgba32Uint,
    TextureFormat::Rgba32Sint,
    TextureFormat::Rgba32Float,
    TextureFormat::Stencil8,
    TextureFormat::Depth16Unorm,
    TextureFormat::Depth24Plus,
    TextureFormat::Depth24PlusStencil8,
    TextureFormat::Depth32Float,
    TextureFormat::Depth32FloatStencil8,
    TextureFormat::Bc1RgbaUnorm,
    TextureFormat::Bc1RgbaUnormSrgb,
    TextureFormat::Bc2RgbaUnorm,
    TextureFormat::Bc2RgbaUnormSrgb,
    TextureFormat::Bc3RgbaUnorm,
    TextureFormat::Bc3RgbaUnormSrgb,
    TextureFormat::Bc4RUnorm,
    TextureFormat::Bc4RSnorm,
    TextureFormat::Bc5RgUnorm,
    TextureFormat::Bc5RgSnorm,
    TextureFormat::Bc6hRgbUfloat,
    TextureFormat::Bc6hRgbFloat,
    TextureFormat::Bc7RgbaUnorm,
    TextureFormat::Bc7RgbaUnormSrgb,
    TextureFormat::Etc2Rgb8Unorm,
    TextureFormat::Etc2Rgb8UnormSrgb,
    TextureFormat::Etc2Rgb8A1Unorm,
    TextureFormat::Etc2Rgb8A1UnormSrgb,
    TextureFormat::Etc2Rgba8Unorm,
    TextureFormat::Etc2Rgba8UnormSrgb,
    TextureFormat::EacR11Unorm,
    TextureFormat::EacR11Snorm,
    TextureFormat::EacRg11Unorm,
    TextureFormat::EacRg11Snorm,
    TextureFormat::Nv12,
];

#[cfg(test)]
#[path = "../tests/vulkan/formats/mod.rs"]
mod tests;
