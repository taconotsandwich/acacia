use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::status::StatusCode;

pub(super) const VIDEO_ABI_V1: u32 = acacia_video::VIDEO_MANAGED_ABI_V1;

pub(super) fn require_video_abi(actual: u32) -> Result<(), StatusCode> {
    if actual != VIDEO_ABI_V1 {
        set_last_error(&format!(
            "video managed ABI: unsupported version {actual}; expected {VIDEO_ABI_V1}"
        ));
        return Err(StatusCode::InvalidArgument);
    }
    Ok(())
}
