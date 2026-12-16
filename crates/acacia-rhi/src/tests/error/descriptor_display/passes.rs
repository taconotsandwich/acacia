use crate::{
    BufferUsages, CompositeAlphaMode, DescriptorValidationError, PresentMode, QueryType, SubmissionId, TextureAspect,
    TextureDimension, TextureFormat, TextureUsages, TextureViewDimension,
};

use super::assert_message;

#[test]
fn render_pass_messages() {
    let format = TextureFormat::Rgba8Unorm;
    assert_message(
        DescriptorValidationError::RenderPassHasNoAttachments,
        "render pass has no attachments",
    );
    assert_message(
        DescriptorValidationError::AttachmentViewNotSingleMip {
            attachment: "color",
            mip_level_count: 2,
        },
        "color must select exactly one mip level, got 2",
    );
    assert_message(
        DescriptorValidationError::AttachmentViewInvalidDimension {
            attachment: "color",
            dimension: TextureViewDimension::D3,
        },
        &format!(
            "color must use a 2D or 2D-array view, got {:?}",
            TextureViewDimension::D3
        ),
    );
    assert_message(
        DescriptorValidationError::DepthStencilAttachmentHasNoOps,
        "depth/stencil attachment has no operations",
    );
    assert_message(
        DescriptorValidationError::DepthStencilOpsTargetAbsentAspect {
            format,
            aspect: TextureAspect::StencilOnly,
        },
        &format!(
            "depth/stencil operations target an aspect absent from ({format:?}, {:?})",
            TextureAspect::StencilOnly
        ),
    );
    assert_message(
        DescriptorValidationError::InvalidDepthClearValue { value: 2.0 },
        "depth clear value 2 must be finite and in 0.0..=1.0",
    );
    assert_message(
        DescriptorValidationError::IncompatibleResolveAttachment {
            source_format: format,
            destination_format: TextureFormat::Bgra8Unorm,
            source_samples: 4,
            destination_samples: 1,
        },
        &format!(
            "resolve source ({format:?}, 4 samples) is incompatible with target ({:?}, 1 samples)",
            TextureFormat::Bgra8Unorm
        ),
    );
    assert_message(
        DescriptorValidationError::RenderAttachmentGeometryMismatch {
            expected_extent: [1, 2],
            actual_extent: [3, 4],
            expected_samples: 1,
            actual_samples: 4,
            expected_layers: 1,
            actual_layers: 2,
        },
        "render attachment ([3, 4], 4 samples, 2 layers) differs from ([1, 2], 1 samples, 1 layers)",
    );
    assert_message(
        DescriptorValidationError::OverlappingRenderAttachments {
            mip_level: 1,
            array_layer: 2,
        },
        "render attachment subresources overlap at mip 1, layer 2",
    );
    assert_message(
        DescriptorValidationError::ArrayAttachmentRequiresMultiview { layers: 2 },
        "array-layer render attachment (2 layers) requires multiview",
    );
    assert_message(
        DescriptorValidationError::InvalidMultiviewLayerCount { layers: 3 },
        "render attachment layer count 3 is invalid for multiview",
    );
    assert_message(
        DescriptorValidationError::InvalidMultiviewMaskForLayers {
            mask: 0x3,
            expected: 0x1,
            layers: 2,
            max_views: 1,
        },
        "multiview mask 0x3 (expected 0x1) for 2 layers exceeds limit 1",
    );
    assert_message(
        DescriptorValidationError::NonFiniteColorClear,
        "color clear values must be finite",
    );
}

#[test]
fn transfer_and_query_resolve_messages() {
    let usage = BufferUsages::COPY_SRC;
    assert_message(
        DescriptorValidationError::BufferRowStrideNotBlockAligned {
            bytes_per_row: 6,
            block_bytes: 4,
        },
        "buffer row stride 6 is not a multiple of block size 4",
    );
    assert_message(
        DescriptorValidationError::TransferLayoutArithmeticOverflow { field: "offset" },
        "transfer layout offset arithmetic overflowed",
    );
    assert_message(
        DescriptorValidationError::TransferLayoutExceedsRange {
            field: "offset",
            value: 9,
        },
        "transfer layout offset (9) exceeds supported range",
    );
    assert_message(
        DescriptorValidationError::QueryResolveOffsetMisaligned {
            offset: 2,
            alignment: 4,
        },
        "query resolve offset 2 is not aligned to 4",
    );
    assert_message(
        DescriptorValidationError::QueryResolveDestinationOutOfBounds {
            offset: 4,
            size: 8,
            buffer_size: 10,
        },
        "query resolve range 4..+8 exceeds destination buffer size 10",
    );
    assert_message(
        DescriptorValidationError::QueryResolveMissingUsage { usage },
        &format!("query resolve destination lacks QUERY_RESOLVE usage (has {usage:?})"),
    );
}

#[test]
fn submission_and_timestamp_messages() {
    assert_message(
        DescriptorValidationError::QuerySetNotTimestamps {
            actual: QueryType::Occlusion,
        },
        "query set must contain timestamps, got Occlusion",
    );
    assert_message(
        DescriptorValidationError::QueryRangeOutOfBounds {
            start: 2,
            end: 4,
            count: 3,
        },
        "query range 2..4 is empty or exceeds query set count 3",
    );
    assert_message(
        DescriptorValidationError::SubmissionNotSubmitted {
            requested: SubmissionId::new(2).unwrap(),
            latest: Some(SubmissionId::new(1).unwrap()),
        },
        "submission 2 has not been submitted (latest: Some(1))",
    );
    assert_message(
        DescriptorValidationError::SubmissionNotSubmitted {
            requested: SubmissionId::new(2).unwrap(),
            latest: None,
        },
        "submission 2 has not been submitted (latest: None)",
    );
    assert_message(
        DescriptorValidationError::PendingTimestampReadbackConflict,
        "query set already has a different pending timestamp readback",
    );
    assert_message(
        DescriptorValidationError::TimestampSlotRewrittenAfterSubmission {
            slot: 1,
            written_at: SubmissionId::new(3).unwrap(),
            requested_after: SubmissionId::new(2).unwrap(),
        },
        "timestamp slot 1 was rewritten at submission 3 after requested 2",
    );
    assert_message(
        DescriptorValidationError::TimestampSlotNotSubmitted { slot: 1 },
        "timestamp slot 1 has not been submitted",
    );
    assert_message(
        DescriptorValidationError::ReadbackBufferDestroyedWhileReserved,
        "cannot destroy a buffer reserved for readback",
    );
    assert_message(
        DescriptorValidationError::BufferReadbackRangeEmptyOrReversed { start: 4, end: 2 },
        "buffer readback range 4..2 is empty or reversed",
    );
    assert_message(
        DescriptorValidationError::BufferReadbackRangeMisaligned {
            start: 2,
            end: 6,
            start_alignment: 4,
            end_alignment: 4,
        },
        "buffer readback range 2..6 does not satisfy alignments (4, 4)",
    );
    assert_message(
        DescriptorValidationError::BufferReadbackRangeExceedsBuffer {
            end: 12,
            buffer_size: 10,
        },
        "buffer readback end 12 exceeds buffer size 10",
    );
    assert_message(
        DescriptorValidationError::BufferAlreadyHasActiveReadback,
        "buffer already has an active readback",
    );
}

#[test]
fn surface_messages() {
    let format = TextureFormat::Rgba8Unorm;
    let usage = TextureUsages::COPY_SRC;
    assert_message(
        DescriptorValidationError::RawWindowHandleNotSupported { kind: "Wayland" },
        "raw Wayland handle is not supported by raw-window-handle",
    );
    assert_message(
        DescriptorValidationError::RawWindowHandleUnavailable { kind: "Xlib" },
        "raw Xlib handle is unavailable",
    );
    assert_message(
        DescriptorValidationError::NullNativeDisplayHandle { platform: "X11" },
        "X11 display handle is null",
    );
    assert_message(
        DescriptorValidationError::UnsupportedWindowHandle { backend: "Metal" },
        "window handle is unsupported by Metal",
    );
    assert_message(
        DescriptorValidationError::SurfacePresentationUnsupported,
        "selected device cannot present to this surface",
    );
    assert_message(
        DescriptorValidationError::ZeroSurfaceExtent { width: 0, height: 4 },
        "surface extent 0x4 must be nonzero",
    );
    assert_message(
        DescriptorValidationError::EmptySurfaceUsage,
        "surface usage must be nonzero",
    );
    assert_message(
        DescriptorValidationError::ZeroSurfaceFrameLatency,
        "desired maximum frame latency must be nonzero",
    );
    assert_message(
        DescriptorValidationError::SurfaceFrameLatencyOutOfRange {
            requested: 5,
            min: 1,
            max: 3,
        },
        "desired maximum frame latency 5 is outside 1..=3",
    );
    assert_message(
        DescriptorValidationError::SurfaceFormatNotColor { format },
        &format!("surface format {format:?} is not a color format"),
    );
    assert_message(
        DescriptorValidationError::SurfaceFormatUnsupported { format },
        &format!("surface format {format:?} is not supported"),
    );
    assert_message(
        DescriptorValidationError::SurfacePresentModeUnsupported {
            mode: PresentMode::Fifo,
        },
        &format!("present mode {:?} is not supported by surface", PresentMode::Fifo),
    );
    assert_message(
        DescriptorValidationError::SurfaceAlphaModeUnsupported {
            mode: CompositeAlphaMode::Opaque,
        },
        &format!(
            "alpha mode {:?} is not supported by surface",
            CompositeAlphaMode::Opaque
        ),
    );
    assert_message(
        DescriptorValidationError::SurfaceUsageUnsupported { usage },
        &format!("surface usage {usage:?} is not supported"),
    );
    assert_message(
        DescriptorValidationError::SurfaceHasAcquiredFrame,
        "surface already has an acquired frame",
    );
    assert_message(
        DescriptorValidationError::SurfaceNotConfigured,
        "surface must be configured before frame acquisition",
    );
    assert_message(
        DescriptorValidationError::SurfaceFrameIdentityMismatch,
        "surface, token, and texture do not identify the same frame",
    );
    assert_message(
        DescriptorValidationError::SurfaceFrameTextureOwnershipMismatch,
        "transient surface texture does not belong to this frame",
    );
    assert_message(
        DescriptorValidationError::SurfaceFrameTextureCannotBeDestroyed,
        "surface-frame textures are consumed only by present or discard",
    );
    assert_message(
        DescriptorValidationError::DuplicateSurfaceFramePresentation,
        "surface frame was scheduled for presentation more than once",
    );
    assert_message(
        DescriptorValidationError::SurfaceFramePresentationAlreadyScheduled,
        "surface frame presentation was already scheduled",
    );
}

#[test]
fn shared_texture_messages() {
    let format = TextureFormat::Rgba8Unorm;
    assert_message(
        DescriptorValidationError::SharedTextureMustBe2d {
            dimension: TextureDimension::D3,
        },
        &format!("shared texture must be 2D, got {:?}", TextureDimension::D3),
    );
    assert_message(
        DescriptorValidationError::SharedTextureMustBeSingleLayer { layers: 2 },
        "shared texture must have 1 layer, got 2",
    );
    assert_message(
        DescriptorValidationError::SharedTextureMustBeSingleMip { mip_level_count: 2 },
        "shared texture must have 1 mip level, got 2",
    );
    assert_message(
        DescriptorValidationError::SharedTextureMustBeSingleSample { sample_count: 4 },
        "shared texture must have 1 sample, got 4",
    );
    assert_message(
        DescriptorValidationError::SharedTextureFormatUnsupported { format },
        &format!("shared texture must have an uncompressed color format, got {format:?}"),
    );
    assert_message(
        DescriptorValidationError::SharedTextureViewFormatsNotAllowed,
        "shared texture cannot declare alternate view formats",
    );
    assert_message(
        DescriptorValidationError::SharedTextureCannotBeTransient,
        "shared texture cannot be a transient attachment",
    );
    assert_message(
        DescriptorValidationError::SharedMemoryLayoutNotFromBackend { backend: "Vulkan" },
        "shared memory layout was not exported by a Vulkan device",
    );
    assert_message(
        DescriptorValidationError::SharedTextureDescriptorMismatch,
        "descriptor differs from the one the shared memory was exported with",
    );
    assert_message(
        DescriptorValidationError::SharedTextureNoCompatibleMemoryType,
        "no memory type can hold the shared image",
    );
    assert_message(
        DescriptorValidationError::SharedMemoryHandleWrongKind { expected: "dma-buf" },
        "shared texture import requires a dma-buf handle",
    );
    assert_message(
        DescriptorValidationError::SharedMemoryAllocationIncompatible {
            required_size: 16,
            exported_size: 8,
        },
        "exported shared memory (8B) cannot hold image requiring 16B",
    );
    assert_message(
        DescriptorValidationError::SharedMemoryMachPortMissingIoSurface,
        "Mach port names no IOSurface",
    );
    assert_message(
        DescriptorValidationError::SharedTextureExtentMismatch {
            expected: [1, 2],
            actual: [3, 4],
        },
        "shared surface extent [3, 4] differs from descriptor extent [1, 2]",
    );
}
