use super::*;

fn family(
    queue_flags: vk::QueueFlags,
    codec_operations: vk::VideoCodecOperationFlagsKHR,
) -> VideoQueueFamily {
    VideoQueueFamily {
        queue_flags,
        queue_count: 1,
        codec_operations,
    }
}

const DECODE: vk::QueueFlags = vk::QueueFlags::VIDEO_DECODE_KHR;
const TRANSFER: vk::QueueFlags = vk::QueueFlags::TRANSFER;
const GRAPHICS: vk::QueueFlags = vk::QueueFlags::GRAPHICS;
const AV1: vk::VideoCodecOperationFlagsKHR = vk::VideoCodecOperationFlagsKHR::DECODE_AV1;

#[test]
fn a_decode_family_that_also_transfers_wins() {
    assert_eq!(select_video_decode_family(&[family(DECODE, AV1)]), Some(0));
    assert_eq!(
        select_video_decode_family(&[family(DECODE, AV1), family(DECODE | TRANSFER, AV1)]),
        Some(1)
    );
    assert_eq!(
        select_video_decode_family(&[
            family(DECODE, AV1),
            family(GRAPHICS | DECODE | TRANSFER, AV1)
        ]),
        Some(1)
    );
}

#[test]
fn a_dedicated_decode_family_wins_over_one_shared_with_graphics() {
    let shared = family(GRAPHICS | DECODE | TRANSFER, AV1);
    let dedicated = family(DECODE | TRANSFER, AV1);
    assert_eq!(select_video_decode_family(&[shared, dedicated]), Some(1));
    assert_eq!(select_video_decode_family(&[shared]), Some(0));
    assert_eq!(select_video_decode_family(&[family(GRAPHICS, AV1)]), None);
    assert_eq!(select_video_decode_family(&[]), None);
}
