use super::*;

use std::collections::HashSet;

fn optimal(features: vk::FormatFeatureFlags) -> vk::FormatProperties {
    vk::FormatProperties {
        optimal_tiling_features: features,
        ..Default::default()
    }
}

fn sample_count_limits(counts: vk::SampleCountFlags) -> vk::PhysicalDeviceLimits {
    vk::PhysicalDeviceLimits {
        framebuffer_color_sample_counts: counts,
        framebuffer_depth_sample_counts: counts,
        framebuffer_stencil_sample_counts: counts,
        sampled_image_color_sample_counts: counts,
        sampled_image_integer_sample_counts: counts,
        sampled_image_depth_sample_counts: counts,
        sampled_image_stencil_sample_counts: counts,
        ..Default::default()
    }
}

const EVERY_COMPRESSION: FormatProbeOptions = FormatProbeOptions {
    texture_compression_bc: true,
    texture_compression_etc2: true,
    texture_compression_astc_ldr: true,
    depth_stencil_resolve: false,
};

const SAMPLED: vk::FormatFeatureFlags = vk::FormatFeatureFlags::SAMPLED_IMAGE;

#[test]
fn the_named_and_astc_lists_together_cover_every_format_exactly_once() {
    let formats = all_texture_formats();

    assert_eq!(formats.iter().copied().collect::<HashSet<_>>().len(), formats.len());
}

#[test]
fn every_texture_format_maps_to_a_distinct_primary_vulkan_format() {
    let mut primaries = HashSet::new();

    for format in all_texture_formats() {
        let candidates = vulkan_format_candidates(format);
        assert!(!candidates.is_empty(), "{format:?} has no Vulkan candidate at all");
        assert!(
            primaries.insert(candidates[0]),
            "{format:?} reuses a primary Vulkan format"
        );
    }
}

#[test]
fn only_the_two_implementation_defined_depth_formats_offer_a_fallback() {
    let with_fallback: Vec<_> = all_texture_formats()
        .into_iter()
        .filter(|format| vulkan_format_candidates(*format).len() > 1)
        .collect();

    assert_eq!(
        with_fallback,
        [TextureFormat::Depth24Plus, TextureFormat::Depth24PlusStencil8]
    );
}

#[test]
fn depth24_takes_the_packed_format_when_the_device_can_attach_it() {
    let probed = [
        (
            vk::Format::X8_D24_UNORM_PACK32,
            optimal(vk::FormatFeatureFlags::DEPTH_STENCIL_ATTACHMENT),
        ),
        (
            vk::Format::D32_SFLOAT,
            optimal(vk::FormatFeatureFlags::DEPTH_STENCIL_ATTACHMENT),
        ),
    ];

    let picked = pick_vulkan_format(TextureFormat::Depth24Plus, &probed);

    assert_eq!(picked.map(|(format, _)| format), Some(vk::Format::X8_D24_UNORM_PACK32));
}

#[test]
fn depth24_falls_back_to_d32_when_the_packed_format_is_not_an_attachment() {
    let probed = [
        (vk::Format::X8_D24_UNORM_PACK32, optimal(SAMPLED)),
        (
            vk::Format::D32_SFLOAT,
            optimal(vk::FormatFeatureFlags::DEPTH_STENCIL_ATTACHMENT),
        ),
    ];

    let picked = pick_vulkan_format(TextureFormat::Depth24Plus, &probed);

    assert_eq!(picked.map(|(format, _)| format), Some(vk::Format::D32_SFLOAT));
}

#[test]
fn a_depth_format_no_candidate_can_attach_has_no_pick() {
    let probed = [
        (vk::Format::D24_UNORM_S8_UINT, optimal(SAMPLED)),
        (vk::Format::D32_SFLOAT_S8_UINT, optimal(SAMPLED)),
    ];

    assert!(pick_vulkan_format(TextureFormat::Depth24PlusStencil8, &probed).is_none());
}

#[test]
fn a_color_format_takes_its_primary_candidate_and_never_a_neighbour() {
    let probed = [
        (vk::Format::R8G8B8A8_SRGB, optimal(SAMPLED)),
        (vk::Format::R8G8B8A8_UNORM, optimal(SAMPLED)),
    ];

    let picked = pick_vulkan_format(TextureFormat::Rgba8Unorm, &probed);

    assert_eq!(picked.map(|(format, _)| format), Some(vk::Format::R8G8B8A8_UNORM));
}

#[test]
fn sampling_and_transfer_support_becomes_usages_and_the_filterable_feature() {
    let capability = format_capability(
        TextureFormat::Rgba8Unorm,
        optimal(
            SAMPLED
                | vk::FormatFeatureFlags::SAMPLED_IMAGE_FILTER_LINEAR
                | vk::FormatFeatureFlags::TRANSFER_SRC
                | vk::FormatFeatureFlags::TRANSFER_DST,
        ),
        &sample_count_limits(vk::SampleCountFlags::TYPE_1),
        EVERY_COMPRESSION,
    );

    assert_eq!(
        capability.allowed_usages,
        TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_SRC | TextureUsages::COPY_DST
    );
    assert_eq!(capability.features, TextureFormatFeatures::FILTERABLE);
}

#[test]
fn sampling_without_linear_filtering_is_bindable_but_not_filterable() {
    let capability = format_capability(
        TextureFormat::R32Float,
        optimal(SAMPLED),
        &sample_count_limits(vk::SampleCountFlags::TYPE_1),
        EVERY_COMPRESSION,
    );

    assert!(capability.allowed_usages.contains(TextureUsages::TEXTURE_BINDING));
    assert!(!capability.features.contains(TextureFormatFeatures::FILTERABLE));
}

#[test]
fn storage_image_support_advertises_every_storage_access_and_atomics_separately() {
    let without_atomics = format_capability(
        TextureFormat::Rgba8Unorm,
        optimal(vk::FormatFeatureFlags::STORAGE_IMAGE),
        &sample_count_limits(vk::SampleCountFlags::TYPE_1),
        EVERY_COMPRESSION,
    );
    let with_atomics = format_capability(
        TextureFormat::R32Uint,
        optimal(vk::FormatFeatureFlags::STORAGE_IMAGE | vk::FormatFeatureFlags::STORAGE_IMAGE_ATOMIC),
        &sample_count_limits(vk::SampleCountFlags::TYPE_1),
        EVERY_COMPRESSION,
    );

    assert_eq!(without_atomics.allowed_usages, TextureUsages::STORAGE_BINDING);
    assert_eq!(
        without_atomics.features,
        TextureFormatFeatures::STORAGE_READ_ONLY
            | TextureFormatFeatures::STORAGE_WRITE_ONLY
            | TextureFormatFeatures::STORAGE_READ_WRITE
    );
    assert!(with_atomics.features.contains(TextureFormatFeatures::STORAGE_ATOMIC));
}

#[test]
fn a_two_plane_format_is_sampled_and_copied_but_never_attached_or_stored() {
    let capability = format_capability(
        TextureFormat::Nv12,
        optimal(
            SAMPLED
                | vk::FormatFeatureFlags::SAMPLED_IMAGE_FILTER_LINEAR
                | vk::FormatFeatureFlags::TRANSFER_SRC
                | vk::FormatFeatureFlags::TRANSFER_DST
                | vk::FormatFeatureFlags::COLOR_ATTACHMENT
                | vk::FormatFeatureFlags::COLOR_ATTACHMENT_BLEND
                | vk::FormatFeatureFlags::STORAGE_IMAGE,
        ),
        &sample_count_limits(vk::SampleCountFlags::TYPE_1 | vk::SampleCountFlags::TYPE_4),
        EVERY_COMPRESSION,
    );

    assert_eq!(
        vulkan_format_candidates(TextureFormat::Nv12),
        [vk::Format::G8_B8R8_2PLANE_420_UNORM]
    );
    assert_eq!(
        capability.allowed_usages,
        TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_SRC | TextureUsages::COPY_DST
    );
    assert_eq!(capability.features, TextureFormatFeatures::FILTERABLE);
}

#[test]
fn a_multisampled_color_attachment_can_also_resolve() {
    let capability = format_capability(
        TextureFormat::Rgba8Unorm,
        optimal(vk::FormatFeatureFlags::COLOR_ATTACHMENT | vk::FormatFeatureFlags::COLOR_ATTACHMENT_BLEND),
        &sample_count_limits(vk::SampleCountFlags::TYPE_1 | vk::SampleCountFlags::TYPE_4),
        EVERY_COMPRESSION,
    );

    assert_eq!(capability.allowed_usages, TextureUsages::RENDER_ATTACHMENT);
    assert_eq!(
        capability.features,
        TextureFormatFeatures::BLENDABLE
            | TextureFormatFeatures::MULTISAMPLE_X4
            | TextureFormatFeatures::MULTISAMPLE_RESOLVE
    );
}

#[test]
fn a_single_sample_only_attachment_advertises_no_multisample_feature() {
    let capability = format_capability(
        TextureFormat::Rgba8Unorm,
        optimal(vk::FormatFeatureFlags::COLOR_ATTACHMENT),
        &sample_count_limits(vk::SampleCountFlags::TYPE_1),
        EVERY_COMPRESSION,
    );

    assert_eq!(capability.features, TextureFormatFeatures::empty());
}

#[test]
fn a_depth_attachment_resolves_only_where_the_device_can_resolve_depth() {
    let limits = sample_count_limits(vk::SampleCountFlags::TYPE_1 | vk::SampleCountFlags::TYPE_4);
    let properties = optimal(vk::FormatFeatureFlags::DEPTH_STENCIL_ATTACHMENT);

    let without = format_capability(TextureFormat::Depth32Float, properties, &limits, EVERY_COMPRESSION);
    let with = format_capability(
        TextureFormat::Depth32Float,
        properties,
        &limits,
        FormatProbeOptions {
            depth_stencil_resolve: true,
            ..EVERY_COMPRESSION
        },
    );

    assert!(without.features.contains(TextureFormatFeatures::MULTISAMPLE_X4));
    assert!(!without.features.contains(TextureFormatFeatures::MULTISAMPLE_RESOLVE));
    assert!(with.features.contains(TextureFormatFeatures::MULTISAMPLE_RESOLVE));
}

#[test]
fn each_aspect_reads_the_sample_count_limit_that_describes_it() {
    let limits = vk::PhysicalDeviceLimits {
        framebuffer_color_sample_counts: vk::SampleCountFlags::TYPE_1
            | vk::SampleCountFlags::TYPE_4
            | vk::SampleCountFlags::TYPE_8,
        sampled_image_color_sample_counts: vk::SampleCountFlags::TYPE_1 | vk::SampleCountFlags::TYPE_8,
        sampled_image_integer_sample_counts: vk::SampleCountFlags::TYPE_1 | vk::SampleCountFlags::TYPE_4,
        framebuffer_depth_sample_counts: vk::SampleCountFlags::TYPE_1 | vk::SampleCountFlags::TYPE_4,
        sampled_image_depth_sample_counts: vk::SampleCountFlags::TYPE_1 | vk::SampleCountFlags::TYPE_4,
        framebuffer_stencil_sample_counts: vk::SampleCountFlags::TYPE_1 | vk::SampleCountFlags::TYPE_2,
        sampled_image_stencil_sample_counts: vk::SampleCountFlags::TYPE_1 | vk::SampleCountFlags::TYPE_2,
        ..Default::default()
    };

    assert_eq!(
        attachment_sample_counts(TextureFormat::Rgba8Unorm, &limits),
        vk::SampleCountFlags::TYPE_1 | vk::SampleCountFlags::TYPE_8
    );
    assert_eq!(
        attachment_sample_counts(TextureFormat::Rgba8Uint, &limits),
        vk::SampleCountFlags::TYPE_1 | vk::SampleCountFlags::TYPE_4
    );
    assert_eq!(
        attachment_sample_counts(TextureFormat::Depth32Float, &limits),
        vk::SampleCountFlags::TYPE_1 | vk::SampleCountFlags::TYPE_4
    );
    assert_eq!(
        attachment_sample_counts(TextureFormat::Stencil8, &limits),
        vk::SampleCountFlags::TYPE_1 | vk::SampleCountFlags::TYPE_2
    );
    assert_eq!(
        attachment_sample_counts(TextureFormat::Depth24PlusStencil8, &limits),
        vk::SampleCountFlags::TYPE_1
    );
}

#[test]
fn a_format_the_device_supports_for_nothing_stays_out_of_the_table() {
    let probe = probe_format_capabilities(
        EVERY_COMPRESSION,
        &sample_count_limits(vk::SampleCountFlags::TYPE_1),
        |_| vk::FormatProperties::default(),
    );

    assert!(probe.capabilities.is_empty());
    assert!(!probe.float32_filterable);
    assert!(!probe.texture_format_16bit_norm);
}

#[test]
fn a_compressed_family_is_omitted_wholesale_when_its_device_feature_is_off() {
    let probe = probe_format_capabilities(
        FormatProbeOptions {
            texture_compression_bc: false,
            texture_compression_etc2: true,
            texture_compression_astc_ldr: true,
            depth_stencil_resolve: false,
        },
        &sample_count_limits(vk::SampleCountFlags::TYPE_1),
        |_| optimal(SAMPLED),
    );
    let advertised: HashSet<_> = probe.capabilities.iter().map(|capability| capability.format).collect();

    assert!(!advertised.contains(&TextureFormat::Bc1RgbaUnorm));
    assert!(!advertised.contains(&TextureFormat::Bc7RgbaUnormSrgb));
    assert!(advertised.contains(&TextureFormat::Etc2Rgb8Unorm));
    assert!(advertised.contains(&TextureFormat::Astc {
        block: AstcBlock::B4x4,
        channel: AstcChannel::Unorm,
    }));
    assert!(advertised.contains(&TextureFormat::Rgba8Unorm));
}

#[test]
fn astc_hdr_is_omitted_until_its_extension_feature_is_negotiated() {
    let probe = probe_format_capabilities(
        EVERY_COMPRESSION,
        &sample_count_limits(vk::SampleCountFlags::TYPE_1),
        |_| optimal(SAMPLED),
    );

    assert!(probe.capabilities.iter().any(|capability| {
        capability.format
            == TextureFormat::Astc {
                block: AstcBlock::B4x4,
                channel: AstcChannel::Unorm,
            }
    }));
    assert!(!probe.capabilities.iter().any(|capability| matches!(
        capability.format,
        TextureFormat::Astc {
            channel: AstcChannel::Hdr,
            ..
        }
    )));
}

#[test]
fn a_depth_format_stays_out_when_no_candidate_can_be_an_attachment() {
    let probe = probe_format_capabilities(
        EVERY_COMPRESSION,
        &sample_count_limits(vk::SampleCountFlags::TYPE_1),
        |_| optimal(SAMPLED),
    );
    let advertised: HashSet<_> = probe.capabilities.iter().map(|capability| capability.format).collect();

    assert!(!advertised.contains(&TextureFormat::Depth24Plus));
    assert!(!advertised.contains(&TextureFormat::Depth24PlusStencil8));
}

#[test]
fn compressed_entries_carry_the_compressed_feature() {
    let probe = probe_format_capabilities(
        EVERY_COMPRESSION,
        &sample_count_limits(vk::SampleCountFlags::TYPE_1),
        |_| optimal(SAMPLED),
    );
    let compressed = probe
        .capabilities
        .iter()
        .find(|capability| capability.format == TextureFormat::Bc7RgbaUnorm)
        .expect("block compression is enabled in this probe");

    assert!(compressed.features.contains(TextureFormatFeatures::COMPRESSED));
}

#[test]
fn the_float32_filterable_bit_cannot_contradict_the_format_table() {
    let filterable = probe_format_capabilities(
        EVERY_COMPRESSION,
        &sample_count_limits(vk::SampleCountFlags::TYPE_1),
        |_| optimal(SAMPLED | vk::FormatFeatureFlags::SAMPLED_IMAGE_FILTER_LINEAR),
    );
    let unfilterable = probe_format_capabilities(
        EVERY_COMPRESSION,
        &sample_count_limits(vk::SampleCountFlags::TYPE_1),
        |format| {
            if format == vk::Format::R32_SFLOAT {
                optimal(SAMPLED)
            } else {
                optimal(SAMPLED | vk::FormatFeatureFlags::SAMPLED_IMAGE_FILTER_LINEAR)
            }
        },
    );
    let r32_float = unfilterable
        .capabilities
        .iter()
        .find(|capability| capability.format == TextureFormat::R32Float)
        .expect("the format is still sampleable");

    assert!(filterable.float32_filterable);
    assert!(!unfilterable.float32_filterable);
    assert!(!r32_float.features.contains(TextureFormatFeatures::FILTERABLE));
}

#[test]
fn the_16bit_norm_feature_needs_all_six_formats_and_not_merely_most() {
    let complete = probe_format_capabilities(
        EVERY_COMPRESSION,
        &sample_count_limits(vk::SampleCountFlags::TYPE_1),
        |_| optimal(SAMPLED),
    );
    let missing_one = probe_format_capabilities(
        EVERY_COMPRESSION,
        &sample_count_limits(vk::SampleCountFlags::TYPE_1),
        |format| {
            if format == vk::Format::R16G16B16A16_SNORM {
                vk::FormatProperties::default()
            } else {
                optimal(SAMPLED)
            }
        },
    );

    assert!(complete.texture_format_16bit_norm);
    assert!(!missing_one.texture_format_16bit_norm);
}

#[test]
fn the_advertised_table_is_ordered_by_format() {
    let probe = probe_format_capabilities(
        EVERY_COMPRESSION,
        &sample_count_limits(vk::SampleCountFlags::TYPE_1),
        |_| optimal(SAMPLED),
    );
    let formats: Vec<_> = probe.capabilities.iter().map(|capability| capability.format).collect();
    let mut sorted = formats.clone();
    sorted.sort_unstable();

    assert_eq!(formats, sorted);
}

#[test]
fn integer_color_formats_use_sampled_image_integer_sample_counts_and_never_resolve() {
    const ALL_INTEGER_COLOR_FORMATS: [TextureFormat; 19] = [
        TextureFormat::R8Uint,
        TextureFormat::R8Sint,
        TextureFormat::R16Uint,
        TextureFormat::R16Sint,
        TextureFormat::Rg8Uint,
        TextureFormat::Rg8Sint,
        TextureFormat::R32Uint,
        TextureFormat::R32Sint,
        TextureFormat::Rg16Uint,
        TextureFormat::Rg16Sint,
        TextureFormat::Rgba8Uint,
        TextureFormat::Rgba8Sint,
        TextureFormat::Rgb10a2Uint,
        TextureFormat::Rg32Uint,
        TextureFormat::Rg32Sint,
        TextureFormat::Rgba16Uint,
        TextureFormat::Rgba16Sint,
        TextureFormat::Rgba32Uint,
        TextureFormat::Rgba32Sint,
    ];

    let narrower_integer = vk::PhysicalDeviceLimits {
        framebuffer_color_sample_counts: vk::SampleCountFlags::TYPE_1
            | vk::SampleCountFlags::TYPE_2
            | vk::SampleCountFlags::TYPE_4
            | vk::SampleCountFlags::TYPE_8,
        sampled_image_color_sample_counts: vk::SampleCountFlags::TYPE_1
            | vk::SampleCountFlags::TYPE_2
            | vk::SampleCountFlags::TYPE_4
            | vk::SampleCountFlags::TYPE_8,
        sampled_image_integer_sample_counts: vk::SampleCountFlags::TYPE_1 | vk::SampleCountFlags::TYPE_4,
        ..Default::default()
    };
    let single_sample_integer = vk::PhysicalDeviceLimits {
        sampled_image_integer_sample_counts: vk::SampleCountFlags::TYPE_1,
        ..narrower_integer
    };
    let narrower_framebuffer = vk::PhysicalDeviceLimits {
        framebuffer_color_sample_counts: vk::SampleCountFlags::TYPE_1 | vk::SampleCountFlags::TYPE_2,
        sampled_image_integer_sample_counts: vk::SampleCountFlags::TYPE_1
            | vk::SampleCountFlags::TYPE_2
            | vk::SampleCountFlags::TYPE_4,
        ..narrower_integer
    };
    let with_ds_resolve = FormatProbeOptions {
        depth_stencil_resolve: true,
        ..EVERY_COMPRESSION
    };

    for format in ALL_INTEGER_COLOR_FORMATS {
        assert_eq!(
            attachment_sample_counts(format, &narrower_integer),
            vk::SampleCountFlags::TYPE_1 | vk::SampleCountFlags::TYPE_4,
            "{format:?} must follow sampled_image_integer_sample_counts"
        );
        let cap = format_capability(
            format,
            optimal(vk::FormatFeatureFlags::COLOR_ATTACHMENT),
            &narrower_integer,
            with_ds_resolve,
        );
        assert_eq!(
            cap.features,
            TextureFormatFeatures::MULTISAMPLE_X4,
            "{format:?} must advertise only integer-supported sample counts and never MULTISAMPLE_RESOLVE"
        );

        let single = format_capability(
            format,
            optimal(vk::FormatFeatureFlags::COLOR_ATTACHMENT),
            &single_sample_integer,
            EVERY_COMPRESSION,
        );
        assert_eq!(
            single.features,
            TextureFormatFeatures::empty(),
            "{format:?} with TYPE_1-only integer limit must advertise no MSAA"
        );

        assert_eq!(
            attachment_sample_counts(format, &narrower_framebuffer),
            vk::SampleCountFlags::TYPE_1 | vk::SampleCountFlags::TYPE_2,
            "{format:?} must also intersect framebuffer_color_sample_counts"
        );
    }

    for format in [
        TextureFormat::Rgba8Unorm,
        TextureFormat::Rgba16Float,
        TextureFormat::Rgb10a2Unorm,
    ] {
        let cap = format_capability(
            format,
            optimal(vk::FormatFeatureFlags::COLOR_ATTACHMENT),
            &narrower_integer,
            EVERY_COMPRESSION,
        );
        assert!(cap.features.contains(TextureFormatFeatures::MULTISAMPLE_X8));
        assert!(cap.features.contains(TextureFormatFeatures::MULTISAMPLE_RESOLVE));
    }
}

#[test]
fn stencil_formats_intersect_sampled_image_stencil_sample_counts() {
    let limits = vk::PhysicalDeviceLimits {
        framebuffer_depth_sample_counts: vk::SampleCountFlags::TYPE_1
            | vk::SampleCountFlags::TYPE_2
            | vk::SampleCountFlags::TYPE_4,
        sampled_image_depth_sample_counts: vk::SampleCountFlags::TYPE_1
            | vk::SampleCountFlags::TYPE_2
            | vk::SampleCountFlags::TYPE_4,
        framebuffer_stencil_sample_counts: vk::SampleCountFlags::TYPE_1
            | vk::SampleCountFlags::TYPE_2
            | vk::SampleCountFlags::TYPE_4,
        sampled_image_stencil_sample_counts: vk::SampleCountFlags::TYPE_1 | vk::SampleCountFlags::TYPE_2,
        ..Default::default()
    };

    assert_eq!(
        attachment_sample_counts(TextureFormat::Stencil8, &limits),
        vk::SampleCountFlags::TYPE_1 | vk::SampleCountFlags::TYPE_2
    );
    assert_eq!(
        attachment_sample_counts(TextureFormat::Depth24PlusStencil8, &limits),
        vk::SampleCountFlags::TYPE_1 | vk::SampleCountFlags::TYPE_2
    );
    assert_eq!(
        attachment_sample_counts(TextureFormat::Depth32FloatStencil8, &limits),
        vk::SampleCountFlags::TYPE_1 | vk::SampleCountFlags::TYPE_2
    );
    assert_eq!(
        attachment_sample_counts(TextureFormat::Depth32Float, &limits),
        vk::SampleCountFlags::TYPE_1 | vk::SampleCountFlags::TYPE_2 | vk::SampleCountFlags::TYPE_4
    );

    let stencil_resolve = format_capability(
        TextureFormat::Stencil8,
        optimal(vk::FormatFeatureFlags::DEPTH_STENCIL_ATTACHMENT),
        &limits,
        FormatProbeOptions {
            depth_stencil_resolve: true,
            ..EVERY_COMPRESSION
        },
    );
    assert_eq!(
        stencil_resolve.features,
        TextureFormatFeatures::MULTISAMPLE_X2 | TextureFormatFeatures::MULTISAMPLE_RESOLVE
    );
}
