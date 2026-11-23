use super::*;

#[test]
fn platform_profile_results_keep_exact_support_and_operational_errors() {
    assert_eq!(profile_result(Ok(())).unwrap().value(), Some(&true));
    for error in [
        vk::Result::ERROR_VIDEO_PICTURE_LAYOUT_NOT_SUPPORTED_KHR,
        vk::Result::ERROR_VIDEO_PROFILE_OPERATION_NOT_SUPPORTED_KHR,
        vk::Result::ERROR_VIDEO_PROFILE_FORMAT_NOT_SUPPORTED_KHR,
        vk::Result::ERROR_VIDEO_PROFILE_CODEC_NOT_SUPPORTED_KHR,
        vk::Result::ERROR_VIDEO_STD_VERSION_NOT_SUPPORTED_KHR,
    ] {
        assert_eq!(profile_result(Err(error)).unwrap().value(), Some(&false));
    }
    let error = profile_result(Err(vk::Result::ERROR_OUT_OF_HOST_MEMORY)).unwrap_err();
    assert!(matches!(
        error,
        RhiError::Backend {
            backend: BackendId::VULKAN,
            ..
        }
    ));
    assert!(
        error
            .to_string()
            .contains("query Vulkan AV1 video decode capabilities")
    );
    assert!(error.to_string().contains("ERROR_OUT_OF_HOST_MEMORY"));
}
