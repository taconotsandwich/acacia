use super::*;

#[test]
fn every_video_session_limit_is_checked_against_the_request() {
    let request = VideoSessionRequest::new(
        vk::Extent2D {
            width: 256,
            height: 256,
        },
        4,
    );
    let supported = capabilities();
    assert!(request.validate(supported).is_ok());

    let mut below_minimum = supported;
    below_minimum.min_coded_extent.width = 512;
    assert!(decline(request, below_minimum).contains("coded extent 256x256"));

    let mut above_maximum = supported;
    above_maximum.max_coded_extent.height = 128;
    assert!(decline(request, above_maximum).contains("128"));

    let mut too_few_slots = supported;
    too_few_slots.max_dpb_slots = request.max_dpb_slots - 1;
    assert!(decline(request, too_few_slots).contains("maxDpbSlots"));

    let mut too_few_references = supported;
    too_few_references.max_active_reference_pictures = request.max_active_reference_pictures - 1;
    assert!(decline(request, too_few_references).contains("maxActiveReferencePictures"));

    let mut level_too_low = supported;
    level_too_low.max_level = request.max_level - 1;
    assert!(decline(request, level_too_low).contains("maxLevel index 3"));
}

fn capabilities() -> VideoCapabilities {
    VideoCapabilities {
        min_bitstream_size_alignment: 1,
        min_coded_extent: vk::Extent2D {
            width: 128,
            height: 128,
        },
        max_coded_extent: vk::Extent2D {
            width: 4_096,
            height: 4_096,
        },
        max_dpb_slots: DPB_SLOT_COUNT as u32,
        max_active_reference_pictures: ACTIVE_REFERENCE_PICTURE_COUNT,
        max_level: 4,
        std_header_version: vk::ExtensionProperties::default(),
    }
}

fn decline(request: VideoSessionRequest, capabilities: VideoCapabilities) -> String {
    request
        .validate(capabilities)
        .expect_err("the reduced capability must decline")
        .to_string()
}
