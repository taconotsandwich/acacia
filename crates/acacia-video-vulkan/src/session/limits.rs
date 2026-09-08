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
mod tests {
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
        too_few_references.max_active_reference_pictures =
            request.max_active_reference_pictures - 1;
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
}
