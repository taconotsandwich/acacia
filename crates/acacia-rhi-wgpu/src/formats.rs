use acacia_rhi::{
    AstcBlock, AstcChannel, BufferUsages, TextureAspect, TextureDimension, TextureFormat, TextureFormatFeatures,
    TextureUsages, TextureViewDimension,
};

pub(crate) fn texture_format(value: TextureFormat) -> wgpu::TextureFormat {
    use TextureFormat as R;
    match value {
        R::R8Unorm => wgpu::TextureFormat::R8Unorm,
        R::R8Snorm => wgpu::TextureFormat::R8Snorm,
        R::R8Uint => wgpu::TextureFormat::R8Uint,
        R::R8Sint => wgpu::TextureFormat::R8Sint,
        R::R16Uint => wgpu::TextureFormat::R16Uint,
        R::R16Sint => wgpu::TextureFormat::R16Sint,
        R::R16Unorm => wgpu::TextureFormat::R16Unorm,
        R::R16Snorm => wgpu::TextureFormat::R16Snorm,
        R::R16Float => wgpu::TextureFormat::R16Float,
        R::Rg8Unorm => wgpu::TextureFormat::Rg8Unorm,
        R::Rg8Snorm => wgpu::TextureFormat::Rg8Snorm,
        R::Rg8Uint => wgpu::TextureFormat::Rg8Uint,
        R::Rg8Sint => wgpu::TextureFormat::Rg8Sint,
        R::R32Uint => wgpu::TextureFormat::R32Uint,
        R::R32Sint => wgpu::TextureFormat::R32Sint,
        R::R32Float => wgpu::TextureFormat::R32Float,
        R::Rg16Uint => wgpu::TextureFormat::Rg16Uint,
        R::Rg16Sint => wgpu::TextureFormat::Rg16Sint,
        R::Rg16Unorm => wgpu::TextureFormat::Rg16Unorm,
        R::Rg16Snorm => wgpu::TextureFormat::Rg16Snorm,
        R::Rg16Float => wgpu::TextureFormat::Rg16Float,
        R::Rgba8Unorm => wgpu::TextureFormat::Rgba8Unorm,
        R::Rgba8UnormSrgb => wgpu::TextureFormat::Rgba8UnormSrgb,
        R::Rgba8Snorm => wgpu::TextureFormat::Rgba8Snorm,
        R::Rgba8Uint => wgpu::TextureFormat::Rgba8Uint,
        R::Rgba8Sint => wgpu::TextureFormat::Rgba8Sint,
        R::Bgra8Unorm => wgpu::TextureFormat::Bgra8Unorm,
        R::Bgra8UnormSrgb => wgpu::TextureFormat::Bgra8UnormSrgb,
        R::Rgb10a2Uint => wgpu::TextureFormat::Rgb10a2Uint,
        R::Rgb10a2Unorm => wgpu::TextureFormat::Rgb10a2Unorm,
        R::Rg11b10Ufloat => wgpu::TextureFormat::Rg11b10Ufloat,
        R::Rg32Uint => wgpu::TextureFormat::Rg32Uint,
        R::Rg32Sint => wgpu::TextureFormat::Rg32Sint,
        R::Rg32Float => wgpu::TextureFormat::Rg32Float,
        R::Rgba16Uint => wgpu::TextureFormat::Rgba16Uint,
        R::Rgba16Sint => wgpu::TextureFormat::Rgba16Sint,
        R::Rgba16Unorm => wgpu::TextureFormat::Rgba16Unorm,
        R::Rgba16Snorm => wgpu::TextureFormat::Rgba16Snorm,
        R::Rgba16Float => wgpu::TextureFormat::Rgba16Float,
        R::Rgba32Uint => wgpu::TextureFormat::Rgba32Uint,
        R::Rgba32Sint => wgpu::TextureFormat::Rgba32Sint,
        R::Rgba32Float => wgpu::TextureFormat::Rgba32Float,
        R::Stencil8 => wgpu::TextureFormat::Stencil8,
        R::Depth16Unorm => wgpu::TextureFormat::Depth16Unorm,
        R::Depth24Plus => wgpu::TextureFormat::Depth24Plus,
        R::Depth24PlusStencil8 => wgpu::TextureFormat::Depth24PlusStencil8,
        R::Depth32Float => wgpu::TextureFormat::Depth32Float,
        R::Depth32FloatStencil8 => wgpu::TextureFormat::Depth32FloatStencil8,
        R::Bc1RgbaUnorm => wgpu::TextureFormat::Bc1RgbaUnorm,
        R::Bc1RgbaUnormSrgb => wgpu::TextureFormat::Bc1RgbaUnormSrgb,
        R::Bc2RgbaUnorm => wgpu::TextureFormat::Bc2RgbaUnorm,
        R::Bc2RgbaUnormSrgb => wgpu::TextureFormat::Bc2RgbaUnormSrgb,
        R::Bc3RgbaUnorm => wgpu::TextureFormat::Bc3RgbaUnorm,
        R::Bc3RgbaUnormSrgb => wgpu::TextureFormat::Bc3RgbaUnormSrgb,
        R::Bc4RUnorm => wgpu::TextureFormat::Bc4RUnorm,
        R::Bc4RSnorm => wgpu::TextureFormat::Bc4RSnorm,
        R::Bc5RgUnorm => wgpu::TextureFormat::Bc5RgUnorm,
        R::Bc5RgSnorm => wgpu::TextureFormat::Bc5RgSnorm,
        R::Bc6hRgbUfloat => wgpu::TextureFormat::Bc6hRgbUfloat,
        R::Bc6hRgbFloat => wgpu::TextureFormat::Bc6hRgbFloat,
        R::Bc7RgbaUnorm => wgpu::TextureFormat::Bc7RgbaUnorm,
        R::Bc7RgbaUnormSrgb => wgpu::TextureFormat::Bc7RgbaUnormSrgb,
        R::Etc2Rgb8Unorm => wgpu::TextureFormat::Etc2Rgb8Unorm,
        R::Etc2Rgb8UnormSrgb => wgpu::TextureFormat::Etc2Rgb8UnormSrgb,
        R::Etc2Rgb8A1Unorm => wgpu::TextureFormat::Etc2Rgb8A1Unorm,
        R::Etc2Rgb8A1UnormSrgb => wgpu::TextureFormat::Etc2Rgb8A1UnormSrgb,
        R::Etc2Rgba8Unorm => wgpu::TextureFormat::Etc2Rgba8Unorm,
        R::Etc2Rgba8UnormSrgb => wgpu::TextureFormat::Etc2Rgba8UnormSrgb,
        R::EacR11Unorm => wgpu::TextureFormat::EacR11Unorm,
        R::EacR11Snorm => wgpu::TextureFormat::EacR11Snorm,
        R::EacRg11Unorm => wgpu::TextureFormat::EacRg11Unorm,
        R::EacRg11Snorm => wgpu::TextureFormat::EacRg11Snorm,
        R::Astc { block, channel } => wgpu::TextureFormat::Astc {
            block: astc_block(block),
            channel: astc_channel(channel),
        },
        // Mapped for completeness only: it stays out of `all_texture_formats`,
        // so this backend never advertises it and video reaches it as
        // separate CPU planes.
        R::Nv12 => wgpu::TextureFormat::NV12,
    }
}

pub(crate) fn rhi_texture_format(value: wgpu::TextureFormat) -> Option<TextureFormat> {
    all_texture_formats()
        .into_iter()
        .find(|candidate| texture_format(*candidate) == value)
}

pub(crate) fn all_texture_formats() -> Vec<TextureFormat> {
    use TextureFormat as T;
    let mut formats = vec![
        T::R8Unorm,
        T::R8Snorm,
        T::R8Uint,
        T::R8Sint,
        T::R16Uint,
        T::R16Sint,
        T::R16Unorm,
        T::R16Snorm,
        T::R16Float,
        T::Rg8Unorm,
        T::Rg8Snorm,
        T::Rg8Uint,
        T::Rg8Sint,
        T::R32Uint,
        T::R32Sint,
        T::R32Float,
        T::Rg16Uint,
        T::Rg16Sint,
        T::Rg16Unorm,
        T::Rg16Snorm,
        T::Rg16Float,
        T::Rgba8Unorm,
        T::Rgba8UnormSrgb,
        T::Rgba8Snorm,
        T::Rgba8Uint,
        T::Rgba8Sint,
        T::Bgra8Unorm,
        T::Bgra8UnormSrgb,
        T::Rgb10a2Uint,
        T::Rgb10a2Unorm,
        T::Rg11b10Ufloat,
        T::Rg32Uint,
        T::Rg32Sint,
        T::Rg32Float,
        T::Rgba16Uint,
        T::Rgba16Sint,
        T::Rgba16Unorm,
        T::Rgba16Snorm,
        T::Rgba16Float,
        T::Rgba32Uint,
        T::Rgba32Sint,
        T::Rgba32Float,
        T::Stencil8,
        T::Depth16Unorm,
        T::Depth24Plus,
        T::Depth24PlusStencil8,
        T::Depth32Float,
        T::Depth32FloatStencil8,
        T::Bc1RgbaUnorm,
        T::Bc1RgbaUnormSrgb,
        T::Bc2RgbaUnorm,
        T::Bc2RgbaUnormSrgb,
        T::Bc3RgbaUnorm,
        T::Bc3RgbaUnormSrgb,
        T::Bc4RUnorm,
        T::Bc4RSnorm,
        T::Bc5RgUnorm,
        T::Bc5RgSnorm,
        T::Bc6hRgbUfloat,
        T::Bc6hRgbFloat,
        T::Bc7RgbaUnorm,
        T::Bc7RgbaUnormSrgb,
        T::Etc2Rgb8Unorm,
        T::Etc2Rgb8UnormSrgb,
        T::Etc2Rgb8A1Unorm,
        T::Etc2Rgb8A1UnormSrgb,
        T::Etc2Rgba8Unorm,
        T::Etc2Rgba8UnormSrgb,
        T::EacR11Unorm,
        T::EacR11Snorm,
        T::EacRg11Unorm,
        T::EacRg11Snorm,
    ];
    for block in [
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
    ] {
        for channel in [AstcChannel::Unorm, AstcChannel::UnormSrgb, AstcChannel::Hdr] {
            formats.push(T::Astc { block, channel });
        }
    }
    formats
}

pub(crate) fn texture_usages(value: TextureUsages) -> wgpu::TextureUsages {
    let mut usages = wgpu::TextureUsages::empty();
    copy_flag(
        value,
        TextureUsages::COPY_SRC,
        &mut usages,
        wgpu::TextureUsages::COPY_SRC,
    );
    copy_flag(
        value,
        TextureUsages::COPY_DST,
        &mut usages,
        wgpu::TextureUsages::COPY_DST,
    );
    copy_flag(
        value,
        TextureUsages::TEXTURE_BINDING,
        &mut usages,
        wgpu::TextureUsages::TEXTURE_BINDING,
    );
    copy_flag(
        value,
        TextureUsages::STORAGE_BINDING,
        &mut usages,
        wgpu::TextureUsages::STORAGE_BINDING,
    );
    copy_flag(
        value,
        TextureUsages::RENDER_ATTACHMENT,
        &mut usages,
        wgpu::TextureUsages::RENDER_ATTACHMENT,
    );
    usages
}

pub(crate) fn rhi_texture_usages(value: wgpu::TextureUsages) -> TextureUsages {
    let mut usages = TextureUsages::empty();
    copy_flag(
        value,
        wgpu::TextureUsages::COPY_SRC,
        &mut usages,
        TextureUsages::COPY_SRC,
    );
    copy_flag(
        value,
        wgpu::TextureUsages::COPY_DST,
        &mut usages,
        TextureUsages::COPY_DST,
    );
    copy_flag(
        value,
        wgpu::TextureUsages::TEXTURE_BINDING,
        &mut usages,
        TextureUsages::TEXTURE_BINDING,
    );
    copy_flag(
        value,
        wgpu::TextureUsages::STORAGE_BINDING,
        &mut usages,
        TextureUsages::STORAGE_BINDING,
    );
    copy_flag(
        value,
        wgpu::TextureUsages::RENDER_ATTACHMENT,
        &mut usages,
        TextureUsages::RENDER_ATTACHMENT,
    );
    usages
}

pub(crate) fn buffer_usages(value: BufferUsages) -> wgpu::BufferUsages {
    let mut usages = wgpu::BufferUsages::empty();
    for (source, target) in [
        (BufferUsages::MAP_READ, wgpu::BufferUsages::MAP_READ),
        (BufferUsages::COPY_SRC, wgpu::BufferUsages::COPY_SRC),
        (BufferUsages::COPY_DST, wgpu::BufferUsages::COPY_DST),
        (BufferUsages::INDEX, wgpu::BufferUsages::INDEX),
        (BufferUsages::VERTEX, wgpu::BufferUsages::VERTEX),
        (BufferUsages::UNIFORM, wgpu::BufferUsages::UNIFORM),
        (BufferUsages::STORAGE, wgpu::BufferUsages::STORAGE),
        (BufferUsages::INDIRECT, wgpu::BufferUsages::INDIRECT),
        (BufferUsages::QUERY_RESOLVE, wgpu::BufferUsages::QUERY_RESOLVE),
    ] {
        copy_flag(value, source, &mut usages, target);
    }
    usages
}

pub(crate) const fn texture_dimension(value: TextureDimension) -> wgpu::TextureDimension {
    match value {
        TextureDimension::D1 => wgpu::TextureDimension::D1,
        TextureDimension::D2 => wgpu::TextureDimension::D2,
        TextureDimension::D3 => wgpu::TextureDimension::D3,
    }
}

pub(crate) const fn texture_view_dimension(value: TextureViewDimension) -> wgpu::TextureViewDimension {
    match value {
        TextureViewDimension::D1 => wgpu::TextureViewDimension::D1,
        TextureViewDimension::D2 => wgpu::TextureViewDimension::D2,
        TextureViewDimension::D2Array => wgpu::TextureViewDimension::D2Array,
        TextureViewDimension::Cube => wgpu::TextureViewDimension::Cube,
        TextureViewDimension::CubeArray => wgpu::TextureViewDimension::CubeArray,
        TextureViewDimension::D3 => wgpu::TextureViewDimension::D3,
    }
}

pub(crate) const fn texture_aspect(value: TextureAspect) -> wgpu::TextureAspect {
    match value {
        TextureAspect::All => wgpu::TextureAspect::All,
        TextureAspect::StencilOnly => wgpu::TextureAspect::StencilOnly,
        TextureAspect::DepthOnly => wgpu::TextureAspect::DepthOnly,
        TextureAspect::Plane0 => wgpu::TextureAspect::Plane0,
        TextureAspect::Plane1 => wgpu::TextureAspect::Plane1,
    }
}

pub(crate) fn format_features(value: wgpu::TextureFormatFeatures) -> TextureFormatFeatures {
    let source = value.flags;
    let mut features = TextureFormatFeatures::empty();
    for (from, to) in [
        (
            wgpu::TextureFormatFeatureFlags::FILTERABLE,
            TextureFormatFeatures::FILTERABLE,
        ),
        (
            wgpu::TextureFormatFeatureFlags::BLENDABLE,
            TextureFormatFeatures::BLENDABLE,
        ),
        (
            wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X2,
            TextureFormatFeatures::MULTISAMPLE_X2,
        ),
        (
            wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X4,
            TextureFormatFeatures::MULTISAMPLE_X4,
        ),
        (
            wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X8,
            TextureFormatFeatures::MULTISAMPLE_X8,
        ),
        (
            wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X16,
            TextureFormatFeatures::MULTISAMPLE_X16,
        ),
        (
            wgpu::TextureFormatFeatureFlags::MULTISAMPLE_RESOLVE,
            TextureFormatFeatures::MULTISAMPLE_RESOLVE,
        ),
        (
            wgpu::TextureFormatFeatureFlags::STORAGE_READ_ONLY,
            TextureFormatFeatures::STORAGE_READ_ONLY,
        ),
        (
            wgpu::TextureFormatFeatureFlags::STORAGE_WRITE_ONLY,
            TextureFormatFeatures::STORAGE_WRITE_ONLY,
        ),
        (
            wgpu::TextureFormatFeatureFlags::STORAGE_READ_WRITE,
            TextureFormatFeatures::STORAGE_READ_WRITE,
        ),
        (
            wgpu::TextureFormatFeatureFlags::STORAGE_ATOMIC,
            TextureFormatFeatures::STORAGE_ATOMIC,
        ),
    ] {
        copy_flag(source, from, &mut features, to);
    }
    features
}

fn astc_block(value: AstcBlock) -> wgpu::AstcBlock {
    match value {
        AstcBlock::B4x4 => wgpu::AstcBlock::B4x4,
        AstcBlock::B5x4 => wgpu::AstcBlock::B5x4,
        AstcBlock::B5x5 => wgpu::AstcBlock::B5x5,
        AstcBlock::B6x5 => wgpu::AstcBlock::B6x5,
        AstcBlock::B6x6 => wgpu::AstcBlock::B6x6,
        AstcBlock::B8x5 => wgpu::AstcBlock::B8x5,
        AstcBlock::B8x6 => wgpu::AstcBlock::B8x6,
        AstcBlock::B8x8 => wgpu::AstcBlock::B8x8,
        AstcBlock::B10x5 => wgpu::AstcBlock::B10x5,
        AstcBlock::B10x6 => wgpu::AstcBlock::B10x6,
        AstcBlock::B10x8 => wgpu::AstcBlock::B10x8,
        AstcBlock::B10x10 => wgpu::AstcBlock::B10x10,
        AstcBlock::B12x10 => wgpu::AstcBlock::B12x10,
        AstcBlock::B12x12 => wgpu::AstcBlock::B12x12,
    }
}

fn astc_channel(value: AstcChannel) -> wgpu::AstcChannel {
    match value {
        AstcChannel::Unorm => wgpu::AstcChannel::Unorm,
        AstcChannel::UnormSrgb => wgpu::AstcChannel::UnormSrgb,
        AstcChannel::Hdr => wgpu::AstcChannel::Hdr,
    }
}

fn copy_flag<S, T>(source: S, flag: S, target: &mut T, mapped: T)
where
    S: Copy + std::ops::BitAnd<Output = S> + PartialEq,
    T: std::ops::BitOrAssign,
{
    if source & flag == flag {
        *target |= mapped;
    }
}
