use crate::{
    DescriptorValidationError, RhiResult, TextureDescriptor, TextureDimension, TextureFormat, TextureViewDescriptor,
    TextureViewDimension,
};

use super::super::common::invalid_descriptor;

pub struct ValidatedTextureView {
    pub format: TextureFormat,
    pub dimension: TextureViewDimension,
    pub mip_level_count: u32,
    pub array_layer_count: u32,
}

pub fn validate_texture_view(
    view: &TextureViewDescriptor,
    texture: &TextureDescriptor,
) -> RhiResult<ValidatedTextureView> {
    let mip_count = view
        .mip_level_count
        .unwrap_or(texture.mip_level_count.saturating_sub(view.base_mip_level));
    let layer_count = if texture.dimension == TextureDimension::D3 {
        1
    } else {
        view.array_layer_count
            .unwrap_or(texture.size.depth_or_array_layers.saturating_sub(view.base_array_layer))
    };
    if mip_count == 0
        || view
            .base_mip_level
            .checked_add(mip_count)
            .is_none_or(|end| end > texture.mip_level_count)
    {
        return Err(invalid_descriptor(
            "texture view",
            DescriptorValidationError::TextureViewMipRangeOutOfBounds {
                base_mip_level: view.base_mip_level,
                mip_level_count: mip_count,
                texture_mip_level_count: texture.mip_level_count,
            },
        ));
    }
    if layer_count == 0
        || view
            .base_array_layer
            .checked_add(layer_count)
            .is_none_or(|end| end > texture.size.depth_or_array_layers)
    {
        return Err(invalid_descriptor(
            "texture view",
            DescriptorValidationError::TextureViewLayerRangeOutOfBounds {
                base_array_layer: view.base_array_layer,
                array_layer_count: layer_count,
                texture_layers: texture.size.depth_or_array_layers,
            },
        ));
    }
    let format = if texture.format.is_multi_planar() {
        // A multi-planar texture is viewed one plane at a time, as the
        // single-plane format that plane's texels have.
        let Some(plane) = texture.format.plane_format(view.aspect) else {
            return Err(invalid_descriptor(
                "texture view",
                DescriptorValidationError::MultiPlanarViewRequiresPlaneAspect {
                    format: texture.format,
                    aspect: view.aspect,
                },
            ));
        };
        if let Some(actual) = view.format
            && actual != plane
        {
            return Err(invalid_descriptor(
                "texture view",
                DescriptorValidationError::MultiPlanarViewFormatMismatch {
                    aspect: view.aspect,
                    expected: plane,
                    actual,
                },
            ));
        }
        plane
    } else {
        let format = view.format.unwrap_or(texture.format);
        if format != texture.format && !texture.view_formats.contains(&format) {
            return Err(invalid_descriptor(
                "texture view",
                DescriptorValidationError::TextureViewFormatNotDeclared {
                    texture_format: texture.format,
                    view_format: format,
                },
            ));
        }
        if !format.supports_aspect(view.aspect) {
            return Err(invalid_descriptor(
                "texture view",
                DescriptorValidationError::InvalidAspectForFormat {
                    format,
                    aspect: view.aspect,
                },
            ));
        }
        format
    };
    let dimension = view.dimension.unwrap_or(match texture.dimension {
        TextureDimension::D1 => TextureViewDimension::D1,
        TextureDimension::D2 if texture.size.depth_or_array_layers == 1 => TextureViewDimension::D2,
        TextureDimension::D2 => TextureViewDimension::D2Array,
        TextureDimension::D3 => TextureViewDimension::D3,
    });
    let dimension_valid = match (texture.dimension, dimension) {
        (TextureDimension::D1, TextureViewDimension::D1) => view.base_array_layer == 0 && layer_count == 1,
        (TextureDimension::D2, TextureViewDimension::D2) => layer_count == 1,
        (TextureDimension::D2, TextureViewDimension::D2Array) => true,
        (TextureDimension::D2, TextureViewDimension::Cube) => {
            texture.sample_count == 1 && layer_count == 6 && texture.size.width == texture.size.height
        }
        (TextureDimension::D2, TextureViewDimension::CubeArray) => {
            texture.sample_count == 1 && layer_count.is_multiple_of(6) && texture.size.width == texture.size.height
        }
        (TextureDimension::D3, TextureViewDimension::D3) => {
            view.base_array_layer == 0 && view.array_layer_count.is_none()
        }
        _ => false,
    };
    if !dimension_valid {
        return Err(invalid_descriptor(
            "texture view",
            DescriptorValidationError::IncompatibleTextureViewDimension {
                texture_dimension: texture.dimension,
                view_dimension: dimension,
                base_array_layer: view.base_array_layer,
                array_layer_count: layer_count,
            },
        ));
    }
    Ok(ValidatedTextureView {
        format,
        dimension,
        mip_level_count: mip_count,
        array_layer_count: layer_count,
    })
}
