use ash::vk;

use super::ImageFormat;

pub(crate) fn preferred_nv12_format(formats: &[ImageFormat]) -> Option<ImageFormat> {
    select_420_format(formats, &[vk::Format::G8_B8R8_2PLANE_420_UNORM])
}

pub(crate) fn preferred_420_format(formats: &[ImageFormat]) -> Option<ImageFormat> {
    const PREFERRED: [vk::Format; 2] = [
        vk::Format::G8_B8R8_2PLANE_420_UNORM,
        vk::Format::G8_B8_R8_3PLANE_420_UNORM,
    ];
    select_420_format(formats, &PREFERRED)
}

fn select_420_format(formats: &[ImageFormat], allowed: &[vk::Format]) -> Option<ImageFormat> {
    allowed.iter().find_map(|format| {
        formats.iter().copied().find(|candidate| {
            candidate.format == *format
                && candidate.image_type == vk::ImageType::TYPE_2D
                && matches!(candidate.tiling, vk::ImageTiling::OPTIMAL | vk::ImageTiling::LINEAR)
                && identity_mapping(candidate.component_mapping)
        })
    })
}

fn identity_mapping(mapping: vk::ComponentMapping) -> bool {
    [mapping.r, mapping.g, mapping.b, mapping.a]
        .into_iter()
        .all(|component| component == vk::ComponentSwizzle::IDENTITY)
}

pub(crate) fn format_report(formats: &[ImageFormat]) -> String {
    if formats.is_empty() {
        return "none".to_owned();
    }
    formats
        .iter()
        .map(|format| {
            let mapping = format.component_mapping;
            format!(
                "{:?}/tiling={:?}/supportedCreateFlags={:?}/mapping=({:?},{:?},{:?},{:?})",
                format.format, format.tiling, format.supported_create_flags, mapping.r, mapping.g, mapping.b, mapping.a
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}
