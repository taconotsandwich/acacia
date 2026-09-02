use std::cmp::Ordering;

use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::status::StatusCode;

pub(super) const VIDEO_ABI_V1: u32 = acacia_video::VIDEO_MANAGED_ABI_V1;

pub(super) fn require_video_abi(actual: u32) -> Result<(), StatusCode> {
    match actual.cmp(&VIDEO_ABI_V1) {
        Ordering::Equal => Ok(()),
        Ordering::Less => {
            set_last_error(&format!(
                "video managed ABI version {actual} predates first supported version \
                 {VIDEO_ABI_V1}; no pre-v1 ABI exists"
            ));
            Err(StatusCode::InvalidArgument)
        }
        Ordering::Greater => {
            set_last_error(&format!(
                "video managed ABI version {actual} is newer than supported version \
                 {VIDEO_ABI_V1}"
            ));
            Err(StatusCode::InvalidArgument)
        }
    }
}
