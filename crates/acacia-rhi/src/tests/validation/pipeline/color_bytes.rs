use crate::{
    ColorTargetState, ColorWrites, DescriptorValidationError, GraphicsCapabilities, RenderPipelineDescriptor,
    TextureFormat, validation::add_color_attachment_bytes,
};

use super::{
    advertise_color, assert_invalid, assert_limit, capabilities, color_target, render_descriptor,
    validate_render_pipeline,
};

const LIMIT: &str = "max_color_attachment_bytes_per_sample";

/// A pipeline writing one colour target of each format, in order, with every
/// format advertised as renderable.
fn targets(capabilities: &mut GraphicsCapabilities, formats: &[TextureFormat]) -> RenderPipelineDescriptor {
    let mut fragment = color_target(formats[0]);
    fragment.targets = formats
        .iter()
        .map(|&format| {
            advertise_color(capabilities, format);
            Some(ColorTargetState {
                format,
                blend: None,
                write_mask: ColorWrites::ALL,
            })
        })
        .collect();
    let mut descriptor = render_descriptor();
    descriptor.fragment = Some(fragment);
    descriptor
}

#[test]
fn color_attachment_byte_limit_is_typed() {
    let mut capabilities = capabilities();
    capabilities.limits.max_color_attachment_bytes_per_sample = 15;
    advertise_color(&mut capabilities, TextureFormat::Rgba32Float);
    let mut descriptor = render_descriptor();
    descriptor.fragment = Some(color_target(TextureFormat::Rgba32Float));
    let error = validate_render_pipeline(&descriptor, &capabilities).unwrap_err();
    assert_limit(error, LIMIT, 16, 15);
}

#[test]
fn color_attachment_byte_cost_overflow_is_rejected() {
    let error = add_color_attachment_bytes(u32::MAX, TextureFormat::R8Unorm).unwrap_err();
    assert_invalid(
        error,
        DescriptorValidationError::ColorAttachmentByteCostOverflow {
            total: u32::MAX,
            format: TextureFormat::R8Unorm,
        },
    );
    // Padding to the next target's alignment can overflow on its own.
    let error = add_color_attachment_bytes(u32::MAX - 1, TextureFormat::R32Float).unwrap_err();
    assert_invalid(
        error,
        DescriptorValidationError::ColorAttachmentByteCostOverflow {
            total: u32::MAX - 1,
            format: TextureFormat::R32Float,
        },
    );
}

#[test]
fn deferred_gbuffer_targets_cost_26_bytes() {
    use TextureFormat::{Rg8Unorm, Rgba8Unorm, Rgba16Float};

    // The G-buffer pass's targets in order: albedo, normal, metallic-roughness
    // and emissive. Rgba8Unorm costs 8 bytes as a target, not the 4 its texel
    // holds, so the four come to 8 + 8 + 2 + 8.
    let mut capabilities = capabilities();
    let descriptor = targets(&mut capabilities, &[Rgba8Unorm, Rgba16Float, Rg8Unorm, Rgba16Float]);
    assert!(validate_render_pipeline(&descriptor, &capabilities).is_ok());

    capabilities.limits.max_color_attachment_bytes_per_sample = 25;
    let error = validate_render_pipeline(&descriptor, &capabilities).unwrap_err();
    assert_limit(error, LIMIT, 26, 25);
}

#[test]
fn targets_over_32_bytes_under_the_webgpu_count_are_rejected() {
    use TextureFormat::{Bgra8Unorm, R8Unorm, Rg11b10Ufloat, Rgb10a2Unorm, Rgba8Unorm};

    // Each of the first four holds a 4-byte texel but costs 8 bytes as a
    // target, so the set comes to 33 bytes, not the 17 its texels add up to.
    let mut capabilities = capabilities();
    assert_eq!(capabilities.limits.max_color_attachment_bytes_per_sample, 32);
    let descriptor = targets(
        &mut capabilities,
        &[Rgba8Unorm, Bgra8Unorm, Rgb10a2Unorm, Rg11b10Ufloat, R8Unorm],
    );
    let error = validate_render_pipeline(&descriptor, &capabilities).unwrap_err();
    assert_limit(error, LIMIT, 33, 32);
}

#[test]
fn alignment_padding_follows_target_order() {
    use TextureFormat::{R8Unorm, R32Float, Rg16Float, Rgba8Unorm};

    // A 1-byte target ahead of a 4-byte-aligned one pads the total to 4
    // before the second is added; the other way round nothing is padded.
    let mut capabilities = capabilities();
    capabilities.limits.max_color_attachment_bytes_per_sample = 5;
    let unpadded = targets(&mut capabilities, &[R32Float, R8Unorm]);
    assert!(validate_render_pipeline(&unpadded, &capabilities).is_ok());
    let padded = targets(&mut capabilities, &[R8Unorm, R32Float]);
    let error = validate_render_pipeline(&padded, &capabilities).unwrap_err();
    assert_limit(error, LIMIT, 8, 5);

    // Each format pads to its own component size: two bytes for a 16-bit
    // float format, none for an 8-bit one.
    assert_eq!(add_color_attachment_bytes(1, Rg16Float).unwrap(), 6);
    assert_eq!(add_color_attachment_bytes(1, Rgba8Unorm).unwrap(), 9);
}
