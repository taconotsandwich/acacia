use ash::vk;

use crate::probe::{ImageFormat, format_report, preferred_420_format};

#[test]
fn format_selection_rejects_a_mapping_that_would_swap_the_cpu_chroma_planes() {
    let identity = mapping(
        vk::ComponentSwizzle::IDENTITY,
        vk::ComponentSwizzle::IDENTITY,
    );
    let swapped = mapping(vk::ComponentSwizzle::B, vk::ComponentSwizzle::R);
    let formats = [video_format(swapped), video_format(identity)];

    let selected = preferred_420_format(&formats).expect("identity mapping remains usable");
    assert_eq!(selected.component_mapping.r, vk::ComponentSwizzle::IDENTITY);
    assert_eq!(selected.component_mapping.b, vk::ComponentSwizzle::IDENTITY);
    assert!(preferred_420_format(&formats[..1]).is_none());
}

#[test]
fn format_selection_rejects_drm_modifier_tiling_and_reports_it() {
    let mut format = video_format(mapping(
        vk::ComponentSwizzle::IDENTITY,
        vk::ComponentSwizzle::IDENTITY,
    ));
    format.tiling = vk::ImageTiling::DRM_FORMAT_MODIFIER_EXT;

    assert!(preferred_420_format(&[format]).is_none());
    assert!(format_report(&[format]).contains("DRM_FORMAT_MODIFIER_EXT"));
}

#[test]
fn supported_protected_sparse_and_disjoint_flags_are_not_requested() {
    let mut format = video_format(mapping(
        vk::ComponentSwizzle::IDENTITY,
        vk::ComponentSwizzle::IDENTITY,
    ));
    format.supported_create_flags = vk::ImageCreateFlags::PROTECTED
        | vk::ImageCreateFlags::SPARSE_BINDING
        | vk::ImageCreateFlags::DISJOINT;

    let selected = preferred_420_format(&[format])
        .expect("optional supported flags do not make the direct image unusable");

    assert!(selected.direct_create_flags().is_empty());
    let report = format_report(&[selected]);
    assert!(report.contains("PROTECTED"));
    assert!(report.contains("SPARSE_BINDING"));
    assert!(report.contains("DISJOINT"));
}

fn mapping(r: vk::ComponentSwizzle, b: vk::ComponentSwizzle) -> vk::ComponentMapping {
    vk::ComponentMapping::default()
        .r(r)
        .g(vk::ComponentSwizzle::IDENTITY)
        .b(b)
        .a(vk::ComponentSwizzle::IDENTITY)
}

fn video_format(component_mapping: vk::ComponentMapping) -> ImageFormat {
    ImageFormat {
        format: vk::Format::G8_B8R8_2PLANE_420_UNORM,
        component_mapping,
        supported_create_flags: vk::ImageCreateFlags::empty(),
        image_type: vk::ImageType::TYPE_2D,
        tiling: vk::ImageTiling::OPTIMAL,
        usage: vk::ImageUsageFlags::VIDEO_DECODE_DST_KHR | vk::ImageUsageFlags::TRANSFER_SRC,
    }
}
