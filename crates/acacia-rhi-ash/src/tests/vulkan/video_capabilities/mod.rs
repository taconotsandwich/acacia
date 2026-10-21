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
