use ash::vk;

use super::error::SessionError;

/// Owned 8-bit 4:2:0 planes copied from the decoded Vulkan image.
///
/// This readback defeats the point of decoding on the renderer's device. It
/// exists because `acacia_video::FramePayload` cannot carry a GPU image handle;
/// removing it requires a GPU payload variant with device ownership,
/// synchronization, image layout, format, and lifetime represented explicitly.
#[derive(Clone)]
pub(crate) struct DecodedPlanes {
    /// Luma samples, one byte per coded pixel.
    pub(crate) y: Vec<u8>,
    /// Subsampled blue-difference chroma samples.
    pub(crate) u: Vec<u8>,
    /// Subsampled red-difference chroma samples.
    pub(crate) v: Vec<u8>,
}

pub(super) struct PlaneCopyLayout {
    regions: Vec<vk::BufferImageCopy>,
    pub(super) byte_len: usize,
    y_offset: usize,
    y_stride: usize,
    y_width: usize,
    y_height: usize,
    u_offset: usize,
    chroma_stride: usize,
    chroma_width: usize,
    chroma_height: usize,
    v_offset: Option<usize>,
    format: vk::Format,
}

impl PlaneCopyLayout {
    pub(super) fn new(
        format: vk::Format,
        image_extent: vk::Extent2D,
        visible_extent: vk::Extent2D,
        offset_alignment: vk::DeviceSize,
    ) -> Result<Self, SessionError> {
        if visible_extent.width == 0 || visible_extent.height == 0 {
            return Err(SessionError::InvalidSubmission(
                "coded extent must be non-zero".to_owned(),
            ));
        }
        if visible_extent.width > image_extent.width || visible_extent.height > image_extent.height
        {
            return Err(SessionError::InvalidSubmission(format!(
                "coded extent {}x{} exceeds readback image {}x{}",
                visible_extent.width,
                visible_extent.height,
                image_extent.width,
                image_extent.height
            )));
        }
        let image_width = usize::try_from(image_extent.width).map_err(|_| overflow())?;
        let image_height = usize::try_from(image_extent.height).map_err(|_| overflow())?;
        let visible_width = usize::try_from(visible_extent.width).map_err(|_| overflow())?;
        let visible_height = usize::try_from(visible_extent.height).map_err(|_| overflow())?;
        let image_chroma_width = image_width.div_ceil(2);
        let image_chroma_height = image_height.div_ceil(2);
        let visible_chroma_width = visible_width.div_ceil(2);
        let visible_chroma_height = visible_height.div_ceil(2);
        let image_y_len = image_width.checked_mul(image_height).ok_or_else(overflow)?;
        let image_chroma_samples = image_chroma_width
            .checked_mul(image_chroma_height)
            .ok_or_else(overflow)?;
        let alignment = usize::try_from(offset_alignment.max(4)).map_err(|_| overflow())?;
        let u_offset = align_up(image_y_len, alignment)?;
        let (v_offset, byte_len) = match format {
            vk::Format::G8_B8_R8_3PLANE_420_UNORM => {
                let v_offset = align_up(
                    u_offset
                        .checked_add(image_chroma_samples)
                        .ok_or_else(overflow)?,
                    alignment,
                )?;
                let byte_len = v_offset
                    .checked_add(image_chroma_samples)
                    .ok_or_else(overflow)?;
                (Some(v_offset), byte_len)
            }
            vk::Format::G8_B8R8_2PLANE_420_UNORM => {
                let interleaved_len = image_chroma_samples.checked_mul(2).ok_or_else(overflow)?;
                let byte_len = u_offset.checked_add(interleaved_len).ok_or_else(overflow)?;
                (None, byte_len)
            }
            other => {
                return Err(SessionError::Unsupported(format!(
                    "readback does not support Vulkan format {other:?}"
                )));
            }
        };
        // Copy whole plane subresources, then crop on the CPU. A coded picture
        // can be smaller than its sequence image, and an exact-size copy need
        // not satisfy the queue family's minImageTransferGranularity. Reaching
        // the image edge is always valid and keeps the probe independent of a
        // queue-family-specific alignment limitation.
        let mut regions = vec![copy_region(
            0,
            vk::ImageAspectFlags::PLANE_0,
            image_extent.width,
            image_extent.height,
        )];
        regions.push(copy_region(
            u_offset as u64,
            vk::ImageAspectFlags::PLANE_1,
            image_extent.width.div_ceil(2),
            image_extent.height.div_ceil(2),
        ));
        if let Some(v_offset) = v_offset {
            regions.push(copy_region(
                v_offset as u64,
                vk::ImageAspectFlags::PLANE_2,
                image_extent.width.div_ceil(2),
                image_extent.height.div_ceil(2),
            ));
        }
        Ok(Self {
            regions,
            byte_len,
            y_offset: 0,
            y_stride: image_width,
            y_width: visible_width,
            y_height: visible_height,
            u_offset,
            chroma_stride: image_chroma_width,
            chroma_width: visible_chroma_width,
            chroma_height: visible_chroma_height,
            v_offset,
            format,
        })
    }

    pub(super) fn regions_for_layer(&self, base_array_layer: u32) -> Vec<vk::BufferImageCopy> {
        self.regions
            .iter()
            .copied()
            .map(|mut region| {
                region.image_subresource.base_array_layer = base_array_layer;
                region
            })
            .collect()
    }

    pub(super) fn unpack(&self, bytes: &[u8]) -> Result<DecodedPlanes, SessionError> {
        let y = copy_rows(
            bytes,
            self.y_offset,
            self.y_stride,
            self.y_width,
            self.y_height,
        )?;
        match self.format {
            vk::Format::G8_B8_R8_3PLANE_420_UNORM => {
                let v_offset = self.v_offset.ok_or_else(|| {
                    SessionError::InvalidSubmission(
                        "three-plane copy layout has no V-plane offset".to_owned(),
                    )
                })?;
                Ok(DecodedPlanes {
                    y,
                    u: copy_rows(
                        bytes,
                        self.u_offset,
                        self.chroma_stride,
                        self.chroma_width,
                        self.chroma_height,
                    )?,
                    v: copy_rows(
                        bytes,
                        v_offset,
                        self.chroma_stride,
                        self.chroma_width,
                        self.chroma_height,
                    )?,
                })
            }
            vk::Format::G8_B8R8_2PLANE_420_UNORM => {
                let sample_count = self
                    .chroma_width
                    .checked_mul(self.chroma_height)
                    .ok_or_else(overflow)?;
                let mut u = Vec::with_capacity(sample_count);
                let mut v = Vec::with_capacity(sample_count);
                let storage_row_bytes = self.chroma_stride.checked_mul(2).ok_or_else(overflow)?;
                let visible_row_bytes = self.chroma_width.checked_mul(2).ok_or_else(overflow)?;
                for row in 0..self.chroma_height {
                    let offset = row_offset(self.u_offset, row, storage_row_bytes)?;
                    let interleaved = checked_slice(bytes, offset, visible_row_bytes)?;
                    for sample in interleaved.as_chunks::<2>().0 {
                        u.push(sample[0]);
                        v.push(sample[1]);
                    }
                }
                Ok(DecodedPlanes { y, u, v })
            }
            other => Err(SessionError::Unsupported(format!(
                "readback does not support Vulkan format {other:?}"
            ))),
        }
    }
}

fn copy_rows(
    bytes: &[u8],
    base: usize,
    stride: usize,
    width: usize,
    height: usize,
) -> Result<Vec<u8>, SessionError> {
    let capacity = width.checked_mul(height).ok_or_else(overflow)?;
    let mut plane = Vec::with_capacity(capacity);
    for row in 0..height {
        let offset = row_offset(base, row, stride)?;
        plane.extend_from_slice(checked_slice(bytes, offset, width)?);
    }
    Ok(plane)
}

fn row_offset(base: usize, row: usize, stride: usize) -> Result<usize, SessionError> {
    base.checked_add(row.checked_mul(stride).ok_or_else(overflow)?)
        .ok_or_else(overflow)
}

fn copy_region(
    buffer_offset: vk::DeviceSize,
    aspect: vk::ImageAspectFlags,
    width: u32,
    height: u32,
) -> vk::BufferImageCopy {
    vk::BufferImageCopy::default()
        .buffer_offset(buffer_offset)
        .buffer_row_length(0)
        .buffer_image_height(0)
        .image_subresource(
            vk::ImageSubresourceLayers::default()
                .aspect_mask(aspect)
                .mip_level(0)
                .base_array_layer(0)
                .layer_count(1),
        )
        .image_offset(vk::Offset3D::default())
        .image_extent(vk::Extent3D {
            width,
            height,
            depth: 1,
        })
}

fn align_up(value: usize, alignment: usize) -> Result<usize, SessionError> {
    let remainder = value % alignment;
    if remainder == 0 {
        Ok(value)
    } else {
        value
            .checked_add(alignment - remainder)
            .ok_or_else(overflow)
    }
}

fn checked_slice(bytes: &[u8], offset: usize, len: usize) -> Result<&[u8], SessionError> {
    let end = offset.checked_add(len).ok_or_else(overflow)?;
    bytes.get(offset..end).ok_or_else(|| {
        SessionError::InvalidSubmission(format!(
            "readback plane range {offset}..{end} exceeds {} bytes",
            bytes.len()
        ))
    })
}

fn overflow() -> SessionError {
    SessionError::InvalidSubmission("frame plane size overflows usize".to_owned())
}
