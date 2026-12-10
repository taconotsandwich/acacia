use super::super::{TextureAspect, TextureCopySide};
use super::{AstcChannel, TextureFormat, TextureFormatFamily, TextureSampleClass};

impl TextureFormat {
    #[must_use]
    pub const fn is_compressed(self) -> bool {
        !matches!(self.block_dimensions(), (1, 1))
    }

    #[must_use]
    pub const fn has_depth_aspect(self) -> bool {
        self.is_depth_stencil() && !matches!(self, Self::Stencil8)
    }

    #[must_use]
    pub const fn has_stencil_aspect(self) -> bool {
        matches!(
            self,
            Self::Stencil8 | Self::Depth24PlusStencil8 | Self::Depth32FloatStencil8
        )
    }

    #[must_use]
    pub const fn supports_aspect(self, aspect: TextureAspect) -> bool {
        match aspect {
            TextureAspect::All => true,
            TextureAspect::StencilOnly => self.has_stencil_aspect(),
            TextureAspect::DepthOnly => self.has_depth_aspect(),
            TextureAspect::Plane0 | TextureAspect::Plane1 => self.is_multi_planar(),
        }
    }

    /// Whether the texels live in more than one plane, each viewed and copied
    /// on its own.
    #[must_use]
    pub const fn is_multi_planar(self) -> bool {
        matches!(self, Self::Nv12)
    }

    /// The single-plane format one plane of a multi-planar format reads as,
    /// which is the format of every view of that plane.
    #[must_use]
    pub const fn plane_format(self, aspect: TextureAspect) -> Option<Self> {
        match (self, aspect) {
            (Self::Nv12, TextureAspect::Plane0) => Some(Self::R8Unorm),
            (Self::Nv12, TextureAspect::Plane1) => Some(Self::Rg8Unorm),
            _ => None,
        }
    }

    /// How many texels of the texture's extent one texel of the selected
    /// plane covers, across and down. A 4:2:0 chroma plane has half the luma
    /// plane's width and height, and copies address it in its own texels.
    #[must_use]
    pub const fn plane_subsampling(self, aspect: TextureAspect) -> (u32, u32) {
        match (self, aspect) {
            (Self::Nv12, TextureAspect::Plane1) => (2, 2),
            _ => (1, 1),
        }
    }

    /// Whether a texture-to-texture copy may move texels between two formats.
    ///
    /// Exact equality. A linear format and its sRGB twin are deliberately *not*
    /// copy-compatible even though they share a texel layout: a Metal
    /// texture-to-texture blit takes a single pixel format, and reaching the
    /// other side of the pair needs a reinterpreting view, which needs the
    /// pixel-format-view usage on every texture at creation. Taxing all texture
    /// creation to buy one spec-legal copy is the wrong trade, and an
    /// exact-format copy works on every backend.
    #[must_use]
    pub const fn is_copy_compatible_with(self, other: Self) -> bool {
        self.stable_code() == other.stable_code()
    }

    /// Whether this format and aspect may take part in a buffer-texture copy
    /// with the texture on the given side.
    ///
    /// Reading a depth plane into a buffer is portable; writing one back is
    /// not. `depth32float` in particular can be copied out but never in, and
    /// the depth plane of a combined format behaves the same way. The formats
    /// whose depth layout is implementation-defined are excluded from both
    /// directions here as well as by having no copy footprint at all.
    #[must_use]
    pub const fn supports_buffer_copy(self, aspect: TextureAspect, side: TextureCopySide) -> bool {
        let depth_plane = matches!(aspect, TextureAspect::All | TextureAspect::DepthOnly);
        let undefined_depth_layout =
            matches!(self, Self::Depth24Plus) || (matches!(self, Self::Depth24PlusStencil8) && depth_plane);
        if undefined_depth_layout {
            return false;
        }
        match side {
            TextureCopySide::Source => true,
            TextureCopySide::Destination => {
                !(depth_plane && matches!(self, Self::Depth32Float | Self::Depth32FloatStencil8))
            }
        }
    }

    /// Whether selecting this aspect selects every plane the format has.
    ///
    /// `All` always does. A single-plane selector does too when the format has
    /// only that plane: the depth aspect of `depth32float` names the whole
    /// texel, while the depth aspect of `depth32float-stencil8` names half of
    /// it. Texture-to-texture copies use this because they move whole texels.
    #[must_use]
    pub const fn aspect_is_whole_format(self, aspect: TextureAspect) -> bool {
        match aspect {
            TextureAspect::All => true,
            TextureAspect::DepthOnly => self.has_depth_aspect() && !self.has_stencil_aspect(),
            TextureAspect::StencilOnly => self.has_stencil_aspect() && !self.has_depth_aspect(),
            TextureAspect::Plane0 | TextureAspect::Plane1 => false,
        }
    }

    #[must_use]
    pub const fn view_family(self) -> TextureFormatFamily {
        let (linear, srgb) = match self {
            Self::Rgba8Unorm | Self::Rgba8UnormSrgb => (Self::Rgba8Unorm, Some(Self::Rgba8UnormSrgb)),
            Self::Bgra8Unorm | Self::Bgra8UnormSrgb => (Self::Bgra8Unorm, Some(Self::Bgra8UnormSrgb)),
            Self::Bc1RgbaUnorm | Self::Bc1RgbaUnormSrgb => (Self::Bc1RgbaUnorm, Some(Self::Bc1RgbaUnormSrgb)),
            Self::Bc2RgbaUnorm | Self::Bc2RgbaUnormSrgb => (Self::Bc2RgbaUnorm, Some(Self::Bc2RgbaUnormSrgb)),
            Self::Bc3RgbaUnorm | Self::Bc3RgbaUnormSrgb => (Self::Bc3RgbaUnorm, Some(Self::Bc3RgbaUnormSrgb)),
            Self::Bc7RgbaUnorm | Self::Bc7RgbaUnormSrgb => (Self::Bc7RgbaUnorm, Some(Self::Bc7RgbaUnormSrgb)),
            Self::Etc2Rgb8Unorm | Self::Etc2Rgb8UnormSrgb => (Self::Etc2Rgb8Unorm, Some(Self::Etc2Rgb8UnormSrgb)),
            Self::Etc2Rgb8A1Unorm | Self::Etc2Rgb8A1UnormSrgb => {
                (Self::Etc2Rgb8A1Unorm, Some(Self::Etc2Rgb8A1UnormSrgb))
            }
            Self::Etc2Rgba8Unorm | Self::Etc2Rgba8UnormSrgb => (Self::Etc2Rgba8Unorm, Some(Self::Etc2Rgba8UnormSrgb)),
            Self::Astc {
                block,
                channel: AstcChannel::Unorm,
            }
            | Self::Astc {
                block,
                channel: AstcChannel::UnormSrgb,
            } => (
                Self::Astc {
                    block,
                    channel: AstcChannel::Unorm,
                },
                Some(Self::Astc {
                    block,
                    channel: AstcChannel::UnormSrgb,
                }),
            ),
            _ => (self, None),
        };
        TextureFormatFamily { linear, srgb }
    }

    #[must_use]
    pub const fn sample_class(self, aspect: TextureAspect) -> Option<TextureSampleClass> {
        if !self.supports_aspect(aspect) {
            return None;
        }
        match aspect {
            TextureAspect::DepthOnly => Some(TextureSampleClass::Depth),
            TextureAspect::StencilOnly => Some(TextureSampleClass::Uint),
            TextureAspect::Plane0 | TextureAspect::Plane1 => Some(TextureSampleClass::Float),
            TextureAspect::All if self.has_depth_aspect() => Some(TextureSampleClass::Depth),
            TextureAspect::All => Some(match self {
                Self::R8Uint
                | Self::R16Uint
                | Self::Rg8Uint
                | Self::R32Uint
                | Self::Rg16Uint
                | Self::Rgba8Uint
                | Self::Rgb10a2Uint
                | Self::Rg32Uint
                | Self::Rgba16Uint
                | Self::Rgba32Uint
                | Self::Stencil8 => TextureSampleClass::Uint,
                Self::R8Sint
                | Self::R16Sint
                | Self::Rg8Sint
                | Self::R32Sint
                | Self::Rg16Sint
                | Self::Rgba8Sint
                | Self::Rg32Sint
                | Self::Rgba16Sint
                | Self::Rgba32Sint => TextureSampleClass::Sint,
                _ => TextureSampleClass::Float,
            }),
        }
    }

    #[must_use]
    pub const fn block_copy_size(self, aspect: TextureAspect) -> Option<u32> {
        if !self.supports_aspect(aspect) {
            return None;
        }
        match (self, aspect) {
            (Self::Depth24PlusStencil8 | Self::Depth32FloatStencil8, TextureAspect::All) => None,
            (_, TextureAspect::StencilOnly) => Some(1),
            // A plane copies as the single-plane format it reads as. The whole
            // multi-planar texel has no footprint, so `All` falls through to
            // `texel_bytes` and finds none.
            (_, TextureAspect::Plane0 | TextureAspect::Plane1) => match self.plane_format(aspect) {
                Some(plane) => plane.texel_bytes(),
                None => None,
            },
            (_, TextureAspect::All | TextureAspect::DepthOnly) => match self {
                Self::Stencil8 => Some(1),
                Self::Depth16Unorm => Some(2),
                // A `depth24plus` depth aspect has an implementation-defined
                // layout, so it has no portable copy footprint and cannot take
                // part in a buffer-texture copy at all.
                Self::Depth24Plus | Self::Depth24PlusStencil8 => None,
                Self::Depth32Float | Self::Depth32FloatStencil8 => Some(4),
                Self::Bc1RgbaUnorm
                | Self::Bc1RgbaUnormSrgb
                | Self::Bc4RUnorm
                | Self::Bc4RSnorm
                | Self::Etc2Rgb8Unorm
                | Self::Etc2Rgb8UnormSrgb
                | Self::Etc2Rgb8A1Unorm
                | Self::Etc2Rgb8A1UnormSrgb
                | Self::EacR11Unorm
                | Self::EacR11Snorm => Some(8),
                _ if self.is_compressed() => Some(16),
                _ => self.texel_bytes(),
            },
        }
    }

    /// What a colour attachment of this format adds to a pipeline's bytes
    /// per sample: WebGPU's render-target pixel byte cost. It is not always
    /// the texel size: the four-channel 8-bit normalized formats and the
    /// packed 32-bit formats cost 8 bytes though their texels hold 4.
    #[must_use]
    pub const fn color_attachment_bytes_per_sample(self) -> Option<u32> {
        match self {
            Self::Rgba8Unorm
            | Self::Rgba8UnormSrgb
            | Self::Rgba8Snorm
            | Self::Bgra8Unorm
            | Self::Bgra8UnormSrgb
            | Self::Rgb10a2Uint
            | Self::Rgb10a2Unorm
            | Self::Rg11b10Ufloat => Some(8),
            _ => self.texel_bytes(),
        }
    }

    /// The alignment a pipeline's running bytes per sample is padded to
    /// before this format's attachment cost is added: WebGPU's render-target
    /// component alignment.
    #[must_use]
    pub const fn color_attachment_alignment(self) -> Option<u32> {
        match self {
            Self::R8Unorm
            | Self::R8Snorm
            | Self::R8Uint
            | Self::R8Sint
            | Self::Rg8Unorm
            | Self::Rg8Snorm
            | Self::Rg8Uint
            | Self::Rg8Sint
            | Self::Rgba8Unorm
            | Self::Rgba8UnormSrgb
            | Self::Rgba8Snorm
            | Self::Rgba8Uint
            | Self::Rgba8Sint
            | Self::Bgra8Unorm
            | Self::Bgra8UnormSrgb => Some(1),
            Self::R16Uint
            | Self::R16Sint
            | Self::R16Unorm
            | Self::R16Snorm
            | Self::R16Float
            | Self::Rg16Uint
            | Self::Rg16Sint
            | Self::Rg16Unorm
            | Self::Rg16Snorm
            | Self::Rg16Float
            | Self::Rgba16Uint
            | Self::Rgba16Sint
            | Self::Rgba16Unorm
            | Self::Rgba16Snorm
            | Self::Rgba16Float => Some(2),
            Self::R32Uint
            | Self::R32Sint
            | Self::R32Float
            | Self::Rg32Uint
            | Self::Rg32Sint
            | Self::Rg32Float
            | Self::Rgba32Uint
            | Self::Rgba32Sint
            | Self::Rgba32Float
            | Self::Rgb10a2Uint
            | Self::Rgb10a2Unorm
            | Self::Rg11b10Ufloat => Some(4),
            _ => None,
        }
    }

    /// The size of one texel of an uncompressed colour format.
    const fn texel_bytes(self) -> Option<u32> {
        match self {
            Self::R8Unorm | Self::R8Snorm | Self::R8Uint | Self::R8Sint => Some(1),
            Self::R16Uint
            | Self::R16Sint
            | Self::R16Unorm
            | Self::R16Snorm
            | Self::R16Float
            | Self::Rg8Unorm
            | Self::Rg8Snorm
            | Self::Rg8Uint
            | Self::Rg8Sint => Some(2),
            Self::R32Uint
            | Self::R32Sint
            | Self::R32Float
            | Self::Rg16Uint
            | Self::Rg16Sint
            | Self::Rg16Unorm
            | Self::Rg16Snorm
            | Self::Rg16Float
            | Self::Rgba8Unorm
            | Self::Rgba8UnormSrgb
            | Self::Rgba8Snorm
            | Self::Rgba8Uint
            | Self::Rgba8Sint
            | Self::Bgra8Unorm
            | Self::Bgra8UnormSrgb
            | Self::Rgb10a2Uint
            | Self::Rgb10a2Unorm
            | Self::Rg11b10Ufloat => Some(4),
            Self::Rg32Uint
            | Self::Rg32Sint
            | Self::Rg32Float
            | Self::Rgba16Uint
            | Self::Rgba16Sint
            | Self::Rgba16Unorm
            | Self::Rgba16Snorm
            | Self::Rgba16Float => Some(8),
            Self::Rgba32Uint | Self::Rgba32Sint | Self::Rgba32Float => Some(16),
            _ => None,
        }
    }
}
