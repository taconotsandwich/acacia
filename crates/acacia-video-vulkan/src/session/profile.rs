use ash::vk;
use ash::vk::native::StdVideoAV1Profile_STD_VIDEO_AV1_PROFILE_MAIN;

/// Creates the codec-specific half of Acacia's supported AV1 video profile.
pub(super) fn av1_profile() -> vk::VideoDecodeAV1ProfileInfoKHR<'static> {
    vk::VideoDecodeAV1ProfileInfoKHR::default()
        .std_profile(StdVideoAV1Profile_STD_VIDEO_AV1_PROFILE_MAIN)
        .film_grain_support(false)
}

/// Chains AV1 Main onto the shared 8-bit 4:2:0 Vulkan video profile.
pub(super) fn video_profile<'a>(
    av1: &'a mut vk::VideoDecodeAV1ProfileInfoKHR<'static>,
) -> vk::VideoProfileInfoKHR<'a> {
    vk::VideoProfileInfoKHR::default()
        .video_codec_operation(vk::VideoCodecOperationFlagsKHR::DECODE_AV1)
        .chroma_subsampling(vk::VideoChromaSubsamplingFlagsKHR::TYPE_420)
        .luma_bit_depth(vk::VideoComponentBitDepthFlagsKHR::TYPE_8)
        .chroma_bit_depth(vk::VideoComponentBitDepthFlagsKHR::TYPE_8)
        .push_next(av1)
}
