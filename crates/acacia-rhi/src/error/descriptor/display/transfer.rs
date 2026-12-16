use std::fmt;

use super::super::DescriptorValidationError;

impl DescriptorValidationError {
    /// Transfer, submission, readback and timestamp messages.
    pub(super) fn fmt_transfer_and_submission(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BufferRowStrideNotBlockAligned {
                bytes_per_row,
                block_bytes,
            } => write!(
                f,
                "buffer row stride {bytes_per_row} is not a multiple of block size {block_bytes}"
            ),
            Self::TransferLayoutArithmeticOverflow { field } => {
                write!(f, "transfer layout {field} arithmetic overflowed")
            }
            Self::TransferLayoutExceedsRange { field, value } => {
                write!(f, "transfer layout {field} ({value}) exceeds supported range")
            }
            Self::QueryResolveOffsetMisaligned { offset, alignment } => {
                write!(f, "query resolve offset {offset} is not aligned to {alignment}")
            }
            Self::QueryResolveDestinationOutOfBounds {
                offset,
                size,
                buffer_size,
            } => write!(
                f,
                "query resolve range {offset}..+{size} exceeds destination buffer size {buffer_size}"
            ),
            Self::QueryResolveMissingUsage { usage } => {
                write!(f, "query resolve destination lacks QUERY_RESOLVE usage (has {usage:?})")
            }

            Self::QuerySetNotTimestamps { actual } => {
                write!(f, "query set must contain timestamps, got {actual:?}")
            }
            Self::QueryRangeOutOfBounds { start, end, count } => {
                write!(
                    f,
                    "query range {start}..{end} is empty or exceeds query set count {count}"
                )
            }
            Self::SubmissionNotSubmitted { requested, latest } => write!(
                f,
                "submission {} has not been submitted (latest: {:?})",
                requested.value(),
                latest.map(crate::SubmissionId::value)
            ),
            Self::PendingTimestampReadbackConflict => {
                f.write_str("query set already has a different pending timestamp readback")
            }
            Self::TimestampSlotRewrittenAfterSubmission {
                slot,
                written_at,
                requested_after,
            } => write!(
                f,
                "timestamp slot {slot} was rewritten at submission {} after requested {}",
                written_at.value(),
                requested_after.value()
            ),
            Self::TimestampSlotNotSubmitted { slot } => {
                write!(f, "timestamp slot {slot} has not been submitted")
            }
            Self::ReadbackBufferDestroyedWhileReserved => f.write_str("cannot destroy a buffer reserved for readback"),
            Self::BufferReadbackRangeEmptyOrReversed { start, end } => {
                write!(f, "buffer readback range {start}..{end} is empty or reversed")
            }
            Self::BufferReadbackRangeMisaligned {
                start,
                end,
                start_alignment,
                end_alignment,
            } => write!(
                f,
                "buffer readback range {start}..{end} does not satisfy alignments ({start_alignment}, {end_alignment})"
            ),
            Self::BufferReadbackRangeExceedsBuffer { end, buffer_size } => {
                write!(f, "buffer readback end {end} exceeds buffer size {buffer_size}")
            }
            Self::BufferAlreadyHasActiveReadback => f.write_str("buffer already has an active readback"),
            _ => unreachable!("fmt_transfer_and_submission received a variant outside its group"),
        }
    }

    /// Surface and presentation messages.
    pub(super) fn fmt_surface(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RawWindowHandleNotSupported { kind } => {
                write!(f, "raw {kind} handle is not supported by raw-window-handle")
            }
            Self::RawWindowHandleUnavailable { kind } => {
                write!(f, "raw {kind} handle is unavailable")
            }
            Self::NullNativeDisplayHandle { platform } => {
                write!(f, "{platform} display handle is null")
            }
            Self::UnsupportedWindowHandle { backend } => {
                write!(f, "window handle is unsupported by {backend}")
            }
            Self::SurfacePresentationUnsupported => f.write_str("selected device cannot present to this surface"),
            Self::ZeroSurfaceExtent { width, height } => {
                write!(f, "surface extent {width}x{height} must be nonzero")
            }
            Self::EmptySurfaceUsage => f.write_str("surface usage must be nonzero"),
            Self::ZeroSurfaceFrameLatency => f.write_str("desired maximum frame latency must be nonzero"),
            Self::SurfaceFrameLatencyOutOfRange { requested, min, max } => {
                write!(f, "desired maximum frame latency {requested} is outside {min}..={max}")
            }
            Self::SurfaceFormatNotColor { format } => {
                write!(f, "surface format {format:?} is not a color format")
            }
            Self::SurfaceFormatUnsupported { format } => {
                write!(f, "surface format {format:?} is not supported")
            }
            Self::SurfacePresentModeUnsupported { mode } => {
                write!(f, "present mode {mode:?} is not supported by surface")
            }
            Self::SurfaceAlphaModeUnsupported { mode } => {
                write!(f, "alpha mode {mode:?} is not supported by surface")
            }
            Self::SurfaceUsageUnsupported { usage } => {
                write!(f, "surface usage {usage:?} is not supported")
            }
            Self::SurfaceHasAcquiredFrame => f.write_str("surface already has an acquired frame"),
            Self::SurfaceNotConfigured => f.write_str("surface must be configured before frame acquisition"),
            Self::SurfaceFrameIdentityMismatch => {
                f.write_str("surface, token, and texture do not identify the same frame")
            }
            Self::SurfaceFrameTextureOwnershipMismatch => {
                f.write_str("transient surface texture does not belong to this frame")
            }
            Self::SurfaceFrameTextureCannotBeDestroyed => {
                f.write_str("surface-frame textures are consumed only by present or discard")
            }
            Self::DuplicateSurfaceFramePresentation => {
                f.write_str("surface frame was scheduled for presentation more than once")
            }
            Self::SurfaceFramePresentationAlreadyScheduled => {
                f.write_str("surface frame presentation was already scheduled")
            }
            _ => unreachable!("fmt_surface received a variant outside its group"),
        }
    }

    /// Shared texture messages.
    pub(super) fn fmt_shared_texture(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SharedTextureMustBe2d { dimension } => {
                write!(f, "shared texture must be 2D, got {dimension:?}")
            }
            Self::SharedTextureMustBeSingleLayer { layers } => {
                write!(f, "shared texture must have 1 layer, got {layers}")
            }
            Self::SharedTextureMustBeSingleMip { mip_level_count } => {
                write!(f, "shared texture must have 1 mip level, got {mip_level_count}")
            }
            Self::SharedTextureMustBeSingleSample { sample_count } => {
                write!(f, "shared texture must have 1 sample, got {sample_count}")
            }
            Self::SharedTextureFormatUnsupported { format } => {
                write!(
                    f,
                    "shared texture must have an uncompressed color format, got {format:?}"
                )
            }
            Self::SharedTextureViewFormatsNotAllowed => {
                f.write_str("shared texture cannot declare alternate view formats")
            }
            Self::SharedTextureCannotBeTransient => f.write_str("shared texture cannot be a transient attachment"),
            Self::SharedMemoryLayoutNotFromBackend { backend } => {
                write!(f, "shared memory layout was not exported by a {backend} device")
            }
            Self::SharedTextureDescriptorMismatch => {
                f.write_str("descriptor differs from the one the shared memory was exported with")
            }
            Self::SharedTextureNoCompatibleMemoryType => f.write_str("no memory type can hold the shared image"),
            Self::SharedMemoryHandleWrongKind { expected } => {
                write!(f, "shared texture import requires a {expected} handle")
            }
            Self::SharedMemoryAllocationIncompatible {
                required_size,
                exported_size,
            } => write!(
                f,
                "exported shared memory ({exported_size}B) cannot hold image requiring {required_size}B"
            ),
            Self::SharedMemoryMachPortMissingIOSurface => f.write_str("Mach port names no IOSurface"),
            Self::SharedTextureExtentMismatch { expected, actual } => write!(
                f,
                "shared surface extent {actual:?} differs from descriptor extent {expected:?}"
            ),
            _ => unreachable!("fmt_shared_texture received a variant outside its group"),
        }
    }
}
