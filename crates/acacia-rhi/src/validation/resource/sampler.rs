use crate::{
    AddressMode, FilterMode, GraphicsCapabilities, GraphicsFeatures, MipmapFilterMode, RhiError,
    RhiResult, SamplerBorderColor, SamplerDescriptor,
};

use super::super::common::invalid_descriptor;

pub fn validate_sampler_descriptor(
    descriptor: &SamplerDescriptor,
    capabilities: &GraphicsCapabilities,
) -> RhiResult<()> {
    if !descriptor.lod_min_clamp.is_finite()
        || !descriptor.lod_max_clamp.is_finite()
        || descriptor.lod_min_clamp < 0.0
        || descriptor.lod_min_clamp > descriptor.lod_max_clamp
        || descriptor.max_anisotropy == 0
    {
        return Err(invalid_descriptor(
            "sampler",
            "LOD range or anisotropy is invalid",
        ));
    }
    if descriptor.max_anisotropy != 1
        && (descriptor.mag_filter != FilterMode::Linear
            || descriptor.min_filter != FilterMode::Linear
            || descriptor.mipmap_filter != MipmapFilterMode::Linear)
    {
        return Err(invalid_descriptor(
            "sampler",
            "anisotropic sampling requires every filter to be linear",
        ));
    }
    let uses_border = [
        descriptor.address_mode_u,
        descriptor.address_mode_v,
        descriptor.address_mode_w,
    ]
    .contains(&AddressMode::ClampToBorder);
    if uses_border != descriptor.border_color.is_some() {
        return Err(invalid_descriptor(
            "sampler",
            "border color must be present exactly when clamp-to-border is used",
        ));
    }
    if uses_border
        && !capabilities
            .features
            .contains(GraphicsFeatures::ADDRESS_MODE_CLAMP_TO_BORDER)
    {
        return Err(RhiError::RequiredFeatureMissing {
            feature: "ADDRESS_MODE_CLAMP_TO_BORDER",
        });
    }
    if descriptor.border_color == Some(SamplerBorderColor::Zero)
        && !capabilities
            .features
            .contains(GraphicsFeatures::ADDRESS_MODE_CLAMP_TO_ZERO)
    {
        return Err(RhiError::RequiredFeatureMissing {
            feature: "ADDRESS_MODE_CLAMP_TO_ZERO",
        });
    }
    Ok(())
}
