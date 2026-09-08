use std::collections::BTreeSet;

use ash::vk;
use ash::vk::native::{
    StdVideoAV1FrameType_STD_VIDEO_AV1_FRAME_TYPE_INTRA_ONLY,
    StdVideoAV1FrameType_STD_VIDEO_AV1_FRAME_TYPE_KEY,
};

use super::commands::{ImageSubresourceRecord, PictureResourceRecord, ReferenceRecord};
use super::{
    validate_picture_extent, DecodeSubmission, Session, SessionError, DPB_SLOT_COUNT,
    REFERENCE_NAME_COUNT,
};
use crate::av1::ReferenceSlotError;
use crate::probe::DpbLayout;

impl Session {
    /// Resolves a logical DPB slot to its owning image and per-slot view.
    pub(super) fn dpb_picture_resource(
        &self,
        slot: usize,
    ) -> Result<PictureResourceRecord, SessionError> {
        if slot >= DPB_SLOT_COUNT {
            return Err(SessionError::InvalidSubmission(format!(
                "DPB slot {slot} is outside 0..{DPB_SLOT_COUNT}"
            )));
        }
        let (image_index, view_index, image_array_layer) = match self.support.dpb_layout {
            DpbLayout::SeparateImages => (slot, 0, 0),
            DpbLayout::LayeredImage => (0, slot, slot as u32),
        };
        let resource = self.dpb.get(image_index).ok_or_else(|| {
            SessionError::Unsupported(format!(
                "DPB layout {} has no owning image for slot {slot}",
                self.support.dpb_layout
            ))
        })?;
        let view = resource.view(view_index).ok_or_else(|| {
            SessionError::Unsupported(format!(
                "DPB layout {} has no image view for slot {slot}",
                self.support.dpb_layout
            ))
        })?;
        Ok(PictureResourceRecord {
            image: resource.image,
            view,
            // A picture layer is relative to the view. Layered DPB views each
            // expose exactly one physical layer, so that relative index is 0.
            picture_base_array_layer: 0,
            image_array_layer,
        })
    }

    /// Returns the image ranges transitioned before the first decode.
    pub(super) fn dpb_initialization_resources(
        &self,
    ) -> Result<Vec<ImageSubresourceRecord>, SessionError> {
        match self.support.dpb_layout {
            DpbLayout::SeparateImages => (0..DPB_SLOT_COUNT)
                .map(|slot| {
                    let resource = self.dpb_picture_resource(slot)?;
                    Ok(ImageSubresourceRecord {
                        image: resource.image,
                        base_array_layer: 0,
                        layer_count: 1,
                    })
                })
                .collect(),
            DpbLayout::LayeredImage => {
                let resource = self.dpb_picture_resource(0)?;
                Ok(vec![ImageSubresourceRecord {
                    image: resource.image,
                    base_array_layer: 0,
                    layer_count: DPB_SLOT_COUNT as u32,
                }])
            }
        }
    }

    /// Validates packet ranges before any Vulkan object is mutated.
    pub(super) fn validate_submission(
        &self,
        submission: &DecodeSubmission<'_>,
    ) -> Result<(), SessionError> {
        if submission.packet.is_empty() {
            return Err(SessionError::InvalidSubmission(
                "bitstream packet is empty".to_owned(),
            ));
        }
        validate_picture_extent(
            submission.coded_extent,
            self.support.capabilities.min_coded_extent,
            self.request.max_coded_extent,
        )?;
        if submission.tile_offsets.len() != submission.tile_sizes.len()
            || submission.tile_offsets.is_empty()
        {
            return Err(SessionError::InvalidSubmission(format!(
                "tile offset count {} does not match non-zero tile size count {}",
                submission.tile_offsets.len(),
                submission.tile_sizes.len()
            )));
        }
        if submission.frame_header_offset as usize >= submission.packet.len() {
            return Err(SessionError::InvalidSubmission(format!(
                "frame header offset {} exceeds {} packet bytes",
                submission.frame_header_offset,
                submission.packet.len()
            )));
        }
        for (index, (&offset, &size)) in submission
            .tile_offsets
            .iter()
            .zip(submission.tile_sizes)
            .enumerate()
        {
            let end = u64::from(offset) + u64::from(size);
            if end > submission.packet.len() as u64 {
                return Err(SessionError::InvalidSubmission(format!(
                    "tile {index} range {offset}..{end} exceeds {} packet bytes",
                    submission.packet.len()
                )));
            }
        }
        Ok(())
    }

    /// Resolves seven AV1 reference names to deduplicated physical DPB slots.
    pub(super) fn resolve_references(
        &self,
        submission: &DecodeSubmission<'_>,
    ) -> Result<
        (
            [i32; vk::MAX_VIDEO_AV1_REFERENCES_PER_FRAME_KHR],
            Vec<ReferenceRecord>,
        ),
        SessionError,
    > {
        let mut name_slots = [-1_i32; vk::MAX_VIDEO_AV1_REFERENCES_PER_FRAME_KHR];
        let frame_type = submission.picture_info.frame_type;
        if frame_type == StdVideoAV1FrameType_STD_VIDEO_AV1_FRAME_TYPE_KEY
            || frame_type == StdVideoAV1FrameType_STD_VIDEO_AV1_FRAME_TYPE_INTRA_ONLY
        {
            return Ok((name_slots, Vec::new()));
        }
        let resolved = self
            .reference_slots
            .resolve_references(&submission.reference_frame_indices)
            .map_err(reference_slot_error)?;
        let mut unique_slots = BTreeSet::new();
        for (index, slot) in resolved.into_iter().enumerate() {
            if self.slot_states[slot].is_none() {
                return Err(SessionError::UnfilledDpbSlot {
                    reference_name: submission.reference_frame_indices[index] as usize,
                    slot,
                });
            }
            name_slots[index] = slot as i32;
            unique_slots.insert(slot);
        }
        let references = unique_slots
            .into_iter()
            .map(|slot| {
                let state = self.slot_states[slot].ok_or(SessionError::UnfilledDpbSlot {
                    reference_name: slot,
                    slot,
                })?;
                Ok(ReferenceRecord {
                    slot_index: slot,
                    resource: self.dpb_picture_resource(slot)?,
                    info: state.info,
                    extent: state.extent,
                })
            })
            .collect::<Result<Vec<_>, SessionError>>()?;
        Ok((name_slots, references))
    }

    /// Returns the populated physical slot for one AV1 reference name.
    pub(super) fn populated_slot(&self, reference_name: usize) -> Result<usize, SessionError> {
        let logical_slot = u8::try_from(reference_name).map_err(|_| {
            SessionError::InvalidSubmission(format!(
                "AV1 reference name {reference_name} is outside 0..{REFERENCE_NAME_COUNT}"
            ))
        })?;
        let slot = self
            .reference_slots
            .show_existing(logical_slot)
            .map_err(reference_slot_error)?;
        if self.slot_states[slot].is_none() {
            return Err(SessionError::UnfilledDpbSlot {
                reference_name,
                slot,
            });
        }
        Ok(slot)
    }

    /// Selects the ninth slot not retained under any AV1 reference name.
    pub(super) fn free_dpb_slot(&self) -> Result<usize, SessionError> {
        let occupied = (0_u8..REFERENCE_NAME_COUNT as u8)
            .filter_map(|logical_slot| self.reference_slots.get(logical_slot))
            .copied()
            .collect::<BTreeSet<_>>();
        (0..DPB_SLOT_COUNT)
            .find(|slot| !occupied.contains(slot))
            .ok_or_else(|| {
                SessionError::Unsupported(
                    "all nine AV1 DPB slots are occupied; no setup slot is available".to_owned(),
                )
            })
    }
}

fn reference_slot_error(error: ReferenceSlotError) -> SessionError {
    SessionError::ReferenceSlot(error.to_string())
}
