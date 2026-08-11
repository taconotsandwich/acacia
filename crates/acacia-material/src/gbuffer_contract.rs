use acacia_rhi::{ColorTargetState, ColorWrites, TextureFormat};

pub(crate) struct GBufferAttachment {
    pub(crate) name: &'static str,
    pub(crate) format: TextureFormat,
}

pub(crate) const GBUFFER_ATTACHMENTS: &[GBufferAttachment] = &[
    GBufferAttachment {
        name: "albedo",
        format: TextureFormat::Rgba16Uint,
    },
    GBufferAttachment {
        name: "normal",
        format: TextureFormat::Rgba16Uint,
    },
    GBufferAttachment {
        name: "metallic_roughness",
        format: TextureFormat::Rg16Uint,
    },
    GBufferAttachment {
        name: "emissive",
        format: TextureFormat::Rgba16Float,
    },
    GBufferAttachment {
        name: "model",
        format: TextureFormat::Rgba8Uint,
    },
];

pub(crate) fn gbuffer_color_targets() -> Vec<Option<ColorTargetState>> {
    GBUFFER_ATTACHMENTS
        .iter()
        .map(|attachment| {
            Some(ColorTargetState {
                format: attachment.format,
                blend: None,
                write_mask: ColorWrites::ALL,
            })
        })
        .collect()
}
