use ash::vk;
use ash::vk::native::StdVideoAV1Level;

use super::SessionError;
use crate::probe::VideoCapabilities;

pub(crate) const DPB_SLOT_COUNT: usize = 9;
pub(crate) const ACTIVE_REFERENCE_PICTURE_COUNT: u32 =
    vk::MAX_VIDEO_AV1_REFERENCES_PER_FRAME_KHR as u32;

#[derive(Clone, Copy)]
pub(super) struct VideoSessionRequest {
    pub(super) max_coded_extent: vk::Extent2D,
    pub(super) max_dpb_slots: u32,
    pub(super) max_active_reference_pictures: u32,
    pub(super) max_level: StdVideoAV1Level,
}

impl VideoSessionRequest {
    pub(super) fn new(max_coded_extent: vk::Extent2D, max_level: StdVideoAV1Level) -> Self {
        Self {
            max_coded_extent,
            max_dpb_slots: DPB_SLOT_COUNT as u32,
            max_active_reference_pictures: ACTIVE_REFERENCE_PICTURE_COUNT,
            max_level,
        }
    }

    pub(super) fn validate(self, capabilities: VideoCapabilities) -> Result<(), SessionError> {
        let min = capabilities.min_coded_extent;
        let max = capabilities.max_coded_extent;
        let extent = self.max_coded_extent;
        if extent.width < min.width
            || extent.height < min.height
            || extent.width > max.width
            || extent.height > max.height
        {
            return Err(SessionError::Unsupported(format!(
                "coded extent {}x{} is outside device range {}x{}..={}x{}",
                extent.width, extent.height, min.width, min.height, max.width, max.height
            )));
        }
        if self.max_dpb_slots > capabilities.max_dpb_slots {
            return Err(SessionError::Unsupported(format!(
                "video session requests maxDpbSlots={}, but the device reports maxDpbSlots={}",
                self.max_dpb_slots, capabilities.max_dpb_slots
            )));
        }
        if self.max_active_reference_pictures > capabilities.max_active_reference_pictures {
            return Err(SessionError::Unsupported(format!(
                "video session requests maxActiveReferencePictures={}, but the device reports maxActiveReferencePictures={}",
                self.max_active_reference_pictures, capabilities.max_active_reference_pictures
            )));
        }
        if self.max_level > capabilities.max_level {
            return Err(SessionError::Unsupported(format!(
                "AV1 sequence requests level index {}, but the device reports maxLevel index {}",
                self.max_level, capabilities.max_level
            )));
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/session/limits/mod.rs"]
mod tests;
