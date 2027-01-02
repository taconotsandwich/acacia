use super::*;
use acacia_core::engine::EntityBits;
fn id(window: u64, slot: u32, generation: u32) -> UIDynamicSourceId {
    UIDynamicSourceId::new(
        acacia_core::engine::window_id_from_raw(window),
        Entity::new(slot, generation),
    )
}

#[test]
fn rgba8_frame_bytes_are_four_per_pixel() {
    assert_eq!(UIDynamicSourceFormat::Rgba8.frame_bytes(4, 3), 48);
    assert_eq!(UIDynamicSourceFormat::Rgba8.frame_bytes(0, 3), 0);
}

#[test]
fn an_id_is_the_window_and_the_element_occupant() {
    assert_eq!(id(1, 7, 2), id(1, 7, 2));
    assert_ne!(id(1, 7, 2), id(2, 7, 2));
    assert_ne!(id(1, 7, 2), id(1, 8, 2));
    assert_ne!(id(1, 7, 2), id(1, 7, 3));
}

#[test]
fn ids_that_compare_equal_hash_equal() {
    let mut sources = UIDynamicImageSources::new();
    sources.register(id(1, 7, 2), UIDynamicSourceFormat::Rgba8);
    assert_eq!(sources.format(id(1, 7, 2)), Some(UIDynamicSourceFormat::Rgba8));
}

#[test]
fn registering_reports_whether_the_source_is_new() {
    let mut sources = UIDynamicImageSources::new();
    assert!(sources.register(id(1, 0, 1), UIDynamicSourceFormat::Rgba8));
    assert!(!sources.register(id(1, 0, 1), UIDynamicSourceFormat::Rgba8));
    assert_eq!(sources.len(), 1);
}

#[test]
fn unregistering_reports_whether_the_source_was_there() {
    let mut sources = UIDynamicImageSources::new();
    sources.register(id(1, 0, 1), UIDynamicSourceFormat::Rgba8);
    assert!(sources.unregister(id(1, 0, 1)));
    assert!(!sources.unregister(id(1, 0, 1)));
    assert!(sources.is_empty());
}

#[test]
fn a_remounted_element_is_a_different_source() {
    let mut sources = UIDynamicImageSources::new();
    sources.register(id(1, 4, 1), UIDynamicSourceFormat::Rgba8);
    assert!(sources.contains(id(1, 4, 1)));
    assert!(!sources.contains(id(1, 4, 2)));
    assert_eq!(sources.format(id(1, 4, 2)), None);
}

#[test]
fn the_same_element_on_two_windows_is_two_sources() {
    let mut sources = UIDynamicImageSources::new();
    sources.register(id(1, 4, 1), UIDynamicSourceFormat::Rgba8);
    sources.register(id(2, 4, 1), UIDynamicSourceFormat::Rgba8);
    assert_eq!(sources.len(), 2);
}

#[test]
fn iter_reports_every_registered_source() {
    let mut sources = UIDynamicImageSources::new();
    sources.register(id(1, 4, 1), UIDynamicSourceFormat::Rgba8);
    sources.register(id(1, 5, 1), UIDynamicSourceFormat::Rgba8);
    let mut seen: Vec<u32> = sources.iter().map(|(id, _)| id.element.index()).collect();
    seen.sort_unstable();
    assert_eq!(seen, vec![4, 5]);
}

#[test]
fn a_refusal_says_which_counts_disagreed() {
    let refusal = UIDynamicSourceError::PixelCountMismatch {
        expected: 48,
        found: 12,
    };
    let text = refusal.to_string();
    assert!(text.contains("48"), "{text}");
    assert!(text.contains("12"), "{text}");
}

// -----------------------------------------------------------------------
// Admission: what the registry refuses before any device is involved
// -----------------------------------------------------------------------

fn frame(width: u32, height: u32, pixels: &[u8]) -> UIDynamicFrame<'_> {
    UIDynamicFrame {
        width,
        height,
        revision: 1,
        payload: crate::UIDynamicFramePayload::Rgba8(pixels),
    }
}

#[test]
fn an_unregistered_source_is_refused() {
    let sources = UIDynamicImageSources::new();
    assert!(matches!(
        sources.admit(id(1, 0, 1), &frame(1, 1, &[0; 4])),
        Err(UIDynamicSourceError::Unregistered)
    ));
}

#[test]
fn a_zero_sized_frame_is_refused() {
    let mut sources = UIDynamicImageSources::new();
    sources.register(id(1, 0, 1), UIDynamicSourceFormat::Rgba8);
    assert!(matches!(
        sources.admit(id(1, 0, 1), &frame(0, 4, &[])),
        Err(UIDynamicSourceError::ZeroSized)
    ));
    assert!(matches!(
        sources.admit(id(1, 0, 1), &frame(4, 0, &[])),
        Err(UIDynamicSourceError::ZeroSized)
    ));
}

#[test]
fn a_frame_whose_pixels_do_not_match_its_size_is_refused() {
    let mut sources = UIDynamicImageSources::new();
    sources.register(id(1, 0, 1), UIDynamicSourceFormat::Rgba8);
    assert!(matches!(
        sources.admit(id(1, 0, 1), &frame(2, 2, &[0; 12])),
        Err(UIDynamicSourceError::PixelCountMismatch {
            expected: 16,
            found: 12,
        })
    ));
}

#[test]
fn a_well_formed_frame_is_admitted_with_the_registered_format() {
    let mut sources = UIDynamicImageSources::new();
    sources.register(id(1, 0, 1), UIDynamicSourceFormat::Rgba8);
    assert_eq!(
        sources.admit(id(1, 0, 1), &frame(2, 2, &[0; 16])).ok(),
        Some(UIDynamicSourceFormat::Rgba8)
    );
}

#[test]
fn pumps_run_in_registration_order() {
    fn first(_: &acacia_ecs::World, _: &mut UIDynamicFrameSink<'_>) {}
    fn second(_: &acacia_ecs::World, _: &mut UIDynamicFrameSink<'_>) {}

    let mut pumps = UIDynamicFramePumps::new();
    assert!(pumps.is_empty());
    pumps.register(first);
    pumps.register(second);
    assert_eq!(pumps.len(), 2);
    assert!(std::ptr::fn_addr_eq(pumps.pumps()[0], first as UIDynamicFramePump));
    assert!(std::ptr::fn_addr_eq(pumps.pumps()[1], second as UIDynamicFramePump));
}

#[test]
fn planar_admission_checks_odd_dimensions_strides_and_transforms() {
    let source = id(1, 4, 2);
    let mut sources = UIDynamicImageSources::new();
    sources.register(source, UIDynamicSourceFormat::Yuv420Planar);
    let mut planes = UIDynamicPlanarFrame {
        y: &[0; 11],
        u: &[128; 5],
        v: &[128; 5],
        y_stride: 4,
        uv_stride: 3,
        yuv_conversion_matrix: [0.0; 16],
        gamut_conversion_matrix: [0.0; 9],
        src_transfer_function: [0.0; 4],
        sample_transform: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
    };
    let offered = |planes| UIDynamicFrame {
        width: 3,
        height: 3,
        revision: 0,
        payload: UIDynamicFramePayload::Yuv420Planar(planes),
    };
    assert!(sources.admit(source, &offered(planes)).is_ok());
    planes.v = &[128; 4];
    assert!(matches!(
        sources.admit(source, &offered(planes)),
        Err(UIDynamicSourceError::InvalidPlane { plane: "V" })
    ));
    planes.v = &[128; 5];
    planes.y_stride = 2;
    assert!(matches!(
        sources.admit(source, &offered(planes)),
        Err(UIDynamicSourceError::InvalidPlane { plane: "Y" })
    ));
    planes.y_stride = 4;
    planes.sample_transform[0] = f32::NAN;
    assert!(matches!(
        sources.admit(source, &offered(planes)),
        Err(UIDynamicSourceError::NonFiniteTransform)
    ));
    assert!(matches!(
        sources.admit(source, &frame(3, 3, &[0; 36])),
        Err(UIDynamicSourceError::FormatMismatch)
    ));
    sources.unregister(source);
    assert!(matches!(
        sources.admit(source, &offered(planes)),
        Err(UIDynamicSourceError::Unregistered)
    ));
}

#[test]
fn a_texture_source_holds_no_bytes_and_refuses_packed_pixels() {
    assert_eq!(UIDynamicSourceFormat::Texture.frame_bytes(4, 4), 0);
    let mut sources = UIDynamicImageSources::new();
    sources.register(id(1, 0, 1), UIDynamicSourceFormat::Texture);
    assert!(matches!(
        sources.admit(id(1, 0, 1), &frame(2, 2, &[0; 16])),
        Err(UIDynamicSourceError::FormatMismatch)
    ));
    let text = UIDynamicSourceError::SizeMismatch {
        declared: [4, 2],
        found: [8, 6],
    }
    .to_string();
    assert!(text.contains("4x2") && text.contains("8x6"), "{text}");
}

#[test]
fn an_nv12_source_holds_no_bytes_and_refuses_packed_pixels() {
    assert_eq!(UIDynamicSourceFormat::Nv12.frame_bytes(4, 4), 0);
    let mut sources = UIDynamicImageSources::new();
    sources.register(id(1, 0, 1), UIDynamicSourceFormat::Nv12);
    assert!(matches!(
        sources.admit(id(1, 0, 1), &frame(2, 2, &[0; 16])),
        Err(UIDynamicSourceError::FormatMismatch)
    ));
}

#[test]
fn nv12_metadata_admission_checks_format_plane_count_size_and_transforms() {
    use acacia_rhi::TextureFormat;

    let yuv = [1.0; 16];
    let gamut = [1.0; 9];
    let transfer = [1.0; 4];
    let sample = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

    assert!(
        admit_nv12_metadata(
            TextureFormat::Nv12,
            true,
            [4, 2],
            [4, 2],
            &yuv,
            &gamut,
            &transfer,
            &sample
        )
        .is_ok()
    );
    assert!(matches!(
        admit_nv12_metadata(
            TextureFormat::Rgba8Unorm,
            true,
            [4, 2],
            [4, 2],
            &yuv,
            &gamut,
            &transfer,
            &sample
        ),
        Err(UIDynamicSourceError::UnsupportedFormat(TextureFormat::Rgba8Unorm))
    ));
    assert!(matches!(
        admit_nv12_metadata(
            TextureFormat::Nv12,
            false,
            [4, 2],
            [4, 2],
            &yuv,
            &gamut,
            &transfer,
            &sample
        ),
        Err(UIDynamicSourceError::UnsupportedFormat(TextureFormat::Nv12))
    ));
    assert!(matches!(
        admit_nv12_metadata(
            TextureFormat::Nv12,
            true,
            [8, 2],
            [4, 2],
            &yuv,
            &gamut,
            &transfer,
            &sample
        ),
        Err(UIDynamicSourceError::SizeMismatch {
            declared: [4, 2],
            found: [8, 2]
        })
    ));
    let mut non_finite = sample;
    non_finite[0] = f32::NAN;
    assert!(matches!(
        admit_nv12_metadata(
            TextureFormat::Nv12,
            true,
            [4, 2],
            [4, 2],
            &yuv,
            &gamut,
            &transfer,
            &non_finite
        ),
        Err(UIDynamicSourceError::NonFiniteTransform)
    ));
}
