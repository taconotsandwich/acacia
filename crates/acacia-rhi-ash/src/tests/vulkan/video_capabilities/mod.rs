use super::*;

#[test]
fn unsupported_profile_results_are_absence_not_probe_failures() {
    for result in [
        vk::Result::ERROR_VIDEO_PICTURE_LAYOUT_NOT_SUPPORTED_KHR,
        vk::Result::ERROR_VIDEO_PROFILE_OPERATION_NOT_SUPPORTED_KHR,
        vk::Result::ERROR_VIDEO_PROFILE_FORMAT_NOT_SUPPORTED_KHR,
        vk::Result::ERROR_VIDEO_PROFILE_CODEC_NOT_SUPPORTED_KHR,
        vk::Result::ERROR_VIDEO_STD_VERSION_NOT_SUPPORTED_KHR,
    ] {
        assert!(is_unsupported_video_profile_result(result));
    }
    assert!(!is_unsupported_video_profile_result(
        vk::Result::ERROR_OUT_OF_HOST_MEMORY
    ));
}

#[test]
fn video_queue_dependencies_require_vulkan_1_1_with_sync2_or_vulkan_1_3() {
    assert!(!video_queue_dependencies_available(
        vk::API_VERSION_1_0,
        true
    ));
    assert!(video_queue_dependencies_available(
        vk::API_VERSION_1_1,
        true
    ));
    assert!(!video_queue_dependencies_available(
        vk::API_VERSION_1_2,
        false
    ));
    assert!(video_queue_dependencies_available(
        vk::API_VERSION_1_3,
        false
    ));
}

#[test]
fn av1_decode_queue_requires_both_the_queue_flag_and_codec_operation() {
    let queue = |flags| vk::QueueFamilyProperties {
        queue_flags: flags,
        queue_count: 1,
        ..Default::default()
    };
    let video = |operations| {
        vk::QueueFamilyVideoPropertiesKHR::default().video_codec_operations(operations)
    };
    let decode = vk::QueueFlags::VIDEO_DECODE_KHR;
    let av1 = vk::VideoCodecOperationFlagsKHR::DECODE_AV1;

    assert!(has_av1_video_decode_queue_properties(
        &[queue(decode)],
        &[video(av1)]
    ));
    assert!(!has_av1_video_decode_queue_properties(
        &[queue(vk::QueueFlags::GRAPHICS)],
        &[video(av1)]
    ));
    assert!(!has_av1_video_decode_queue_properties(
        &[queue(decode)],
        &[video(vk::VideoCodecOperationFlagsKHR::DECODE_H264)]
    ));
}
