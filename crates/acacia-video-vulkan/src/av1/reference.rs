use std::error::Error;
use std::fmt::{Display, Formatter};

use super::motion::{FilmGrain, GlobalMotion};
use super::params::{LoopFilter, Segmentation};
use super::{FrameType, ParseError, ParseResult};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReferenceName {
    Last,
    Last2,
    Last3,
    Golden,
    Backward,
    Alternate2,
    Alternate,
}

impl Display for ReferenceName {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        let name = match self {
            Self::Last => "LAST_FRAME",
            Self::Last2 => "LAST2_FRAME",
            Self::Last3 => "LAST3_FRAME",
            Self::Golden => "GOLDEN_FRAME",
            Self::Backward => "BWDREF_FRAME",
            Self::Alternate2 => "ALTREF2_FRAME",
            Self::Alternate => "ALTREF_FRAME",
        };
        formatter.write_str(name)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ReferenceSlotError {
    UnfilledReference {
        reference_name: ReferenceName,
        av1_slot: u8,
    },
    UnfilledShowExisting {
        av1_slot: u8,
    },
    InvalidIndex {
        av1_slot: u8,
    },
}

impl Display for ReferenceSlotError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnfilledReference {
                reference_name,
                av1_slot,
            } => write!(
                formatter,
                "{reference_name} references unfilled AV1 DPB slot {av1_slot}"
            ),
            Self::UnfilledShowExisting { av1_slot } => {
                write!(
                    formatter,
                    "show_existing_frame names unfilled AV1 DPB slot {av1_slot}"
                )
            }
            Self::InvalidIndex { av1_slot } => {
                write!(formatter, "AV1 DPB slot {av1_slot} is outside 0..=7")
            }
        }
    }
}

impl Error for ReferenceSlotError {}

/// Maps AV1's eight logical reference slots to caller-owned Vulkan DPB slots.
#[derive(Clone, Debug)]
pub(crate) struct ReferenceSlots<T> {
    slots: [Option<T>; 8],
}

impl<T> Default for ReferenceSlots<T> {
    fn default() -> Self {
        Self {
            slots: std::array::from_fn(|_| None),
        }
    }
}

impl<T: Clone> ReferenceSlots<T> {
    pub(crate) fn resolve_references(
        &self,
        reference_indices: &[u8; 7],
    ) -> Result<[T; 7], ReferenceSlotError> {
        Ok([
            self.resolve(ReferenceName::Last, reference_indices[0])?,
            self.resolve(ReferenceName::Last2, reference_indices[1])?,
            self.resolve(ReferenceName::Last3, reference_indices[2])?,
            self.resolve(ReferenceName::Golden, reference_indices[3])?,
            self.resolve(ReferenceName::Backward, reference_indices[4])?,
            self.resolve(ReferenceName::Alternate2, reference_indices[5])?,
            self.resolve(ReferenceName::Alternate, reference_indices[6])?,
        ])
    }

    pub(crate) fn show_existing(&self, slot: u8) -> Result<T, ReferenceSlotError> {
        self.slots
            .get(usize::from(slot))
            .ok_or(ReferenceSlotError::InvalidIndex { av1_slot: slot })?
            .clone()
            .ok_or(ReferenceSlotError::UnfilledShowExisting { av1_slot: slot })
    }

    pub(crate) fn refresh(&mut self, refresh_frame_flags: u8, value: T) {
        for (slot, entry) in self.slots.iter_mut().enumerate() {
            if refresh_frame_flags & (1 << slot) != 0 {
                *entry = Some(value.clone());
            }
        }
    }

    pub(crate) fn clear(&mut self) {
        self.slots.fill(None);
    }

    pub(crate) fn get(&self, slot: u8) -> Option<&T> {
        self.slots.get(usize::from(slot)).and_then(Option::as_ref)
    }

    fn resolve(&self, name: ReferenceName, slot: u8) -> Result<T, ReferenceSlotError> {
        self.slots
            .get(usize::from(slot))
            .ok_or(ReferenceSlotError::InvalidIndex { av1_slot: slot })?
            .clone()
            .ok_or(ReferenceSlotError::UnfilledReference {
                reference_name: name,
                av1_slot: slot,
            })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ReferenceMetadata {
    pub(super) frame_type: FrameType,
    pub(super) showable_frame: bool,
    pub(super) frame_id: u32,
    pub(super) order_hint: u8,
    pub(super) upscaled_width: u32,
    pub(super) frame_width: u32,
    pub(super) frame_height: u32,
    pub(super) render_width: u32,
    pub(super) render_height: u32,
    pub(super) segmentation: Segmentation,
    pub(super) loop_filter: LoopFilter,
    pub(super) global_motion: GlobalMotion,
    pub(super) film_grain: FilmGrain,
    pub(super) disable_frame_end_update_cdf: bool,
    pub(super) order_hints: [u8; 8],
    pub(super) ref_frame_sign_bias: u8,
}

#[derive(Clone, Debug, Default)]
pub(super) struct ReferenceState {
    slots: [Option<ReferenceMetadata>; 8],
}

impl ReferenceState {
    pub(super) fn get(&self, slot: u8) -> ParseResult<&ReferenceMetadata> {
        self.slots
            .get(usize::from(slot))
            .and_then(Option::as_ref)
            .ok_or(ParseError::UnfilledReferenceMetadata { slot })
    }

    pub(super) fn optional(&self, slot: u8) -> Option<&ReferenceMetadata> {
        self.slots.get(usize::from(slot)).and_then(Option::as_ref)
    }

    pub(super) fn invalidate(&mut self, slot: usize) {
        if let Some(entry) = self.slots.get_mut(slot) {
            *entry = None;
        }
    }

    pub(super) fn clear(&mut self) {
        self.slots.fill(None);
    }

    pub(super) fn refresh(&mut self, flags: u8, metadata: ReferenceMetadata) {
        for (slot, entry) in self.slots.iter_mut().enumerate() {
            if flags & (1 << slot) != 0 {
                *entry = Some(metadata.clone());
            }
        }
    }

    pub(super) fn film_grain_by_slot(&self) -> [Option<FilmGrain>; 8] {
        std::array::from_fn(|slot| {
            self.slots[slot]
                .as_ref()
                .map(|metadata| metadata.film_grain.clone())
        })
    }
}
