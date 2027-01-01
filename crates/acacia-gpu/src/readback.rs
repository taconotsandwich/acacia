mod async_api;
mod error;
mod registry;
#[cfg(feature = "compute")]
pub use async_api::{BufferReadbackQueue, PendingBufferReadback, execute_buffer_readbacks};
pub use async_api::{
    GpuReadbackRequest, PendingTextureReadback, TextureReadbackQueue, check_texture_readback, execute_texture_readbacks,
};
pub use error::ReadbackError;
pub use registry::{ReadbackEntry, ReadbackHandle, ReadbackRegistry, ReadbackStatus};

use acacia_rhi::{
    BufferDataLayout, BufferDescriptor, BufferUsages, COPY_BYTES_PER_ROW_ALIGNMENT, Extent3d, Origin3d, SubmissionId,
    TextureAspect,
};

use crate::api::{Buffer, CommandEncoderDescriptor, TexelCopyBufferInfo, TexelCopyTextureInfo, Texture};
use crate::device::GpuDevice;
use crate::error::GpuError;

const BYTES_PER_PIXEL: u32 = 4;

pub async fn read_texture_rgba8(gpu: &GpuDevice, texture: &Texture, width: u32, height: u32) -> Vec<u8> {
    let row_bytes = (width * BYTES_PER_PIXEL) as usize;
    let mut result = vec![0; row_bytes * height as usize];
    read_texture_rgba8_into(gpu, texture, width, height, &mut result, row_bytes)
        .await
        .expect("read texture rgba8");
    result
}

/// Read an RGBA8 texture into `out`, placing row `n` of `width` pixels at
/// byte `n * row_stride`. The rows are copied once, from the mapped staging
/// buffer into `out`.
pub async fn read_texture_rgba8_into(
    gpu: &GpuDevice,
    texture: &Texture,
    width: u32,
    height: u32,
    out: &mut [u8],
    row_stride: usize,
) -> Result<(), GpuError> {
    let row_bytes = width * BYTES_PER_PIXEL;
    if row_stride < row_bytes as usize || out.len() < row_stride * height as usize {
        return Err(GpuError::Command(format!(
            "a {width}x{height} RGBA8 readback needs rows of at least {row_bytes} bytes and \
             {row_stride} x {height} bytes in all, found a {}-byte destination",
            out.len()
        )));
    }
    TextureCopy::submit(gpu, texture, width, height)?
        .read_into(gpu, out, row_stride, false)
        .await
}

/// A copy of a buffer range in a mappable staging buffer, padded up to the
/// four-byte copy alignment. The copy is encoded and submitted when this is
/// made, so later writes or buffer destruction come after it; reading waits
/// for that submission.
pub(crate) struct BufferCopy {
    copy: Option<(Buffer, SubmissionId, u64)>,
    requested_size: usize,
}

impl BufferCopy {
    /// Encode and submit a copy of the first `size` bytes of `source`.
    #[cfg(feature = "compute")]
    pub(crate) fn submit(gpu: &GpuDevice, source: &Buffer, size: u64) -> Result<Self, GpuError> {
        Self::submit_range(gpu, source, 0..size, None)
    }

    /// Encode and submit a copy of `range` from `source`, optionally verifying
    /// that `after` has been submitted on `gpu`.
    pub(crate) fn submit_range(
        gpu: &GpuDevice,
        source: &Buffer,
        range: std::ops::Range<u64>,
        after: Option<SubmissionId>,
    ) -> Result<Self, GpuError> {
        if range.start > range.end || range.end > source.size() {
            return Err(GpuError::Command(format!(
                "buffer readback range {:?} exceeds the {}-byte buffer",
                range,
                source.size()
            )));
        }
        if range.is_empty() {
            return Ok(Self {
                copy: None,
                requested_size: 0,
            });
        }
        if !source.usage().contains(BufferUsages::COPY_SRC) {
            return Err(GpuError::Command(
                "buffer readback source lacks COPY_SRC usage or a MAP_READ submission dependency".to_string(),
            ));
        }
        if !range.start.is_multiple_of(4) {
            return Err(GpuError::Command(
                "buffer readback offset must be four-byte aligned".to_string(),
            ));
        }
        if let Some(required) = after {
            gpu.check_submission_submitted(required)?;
        }
        let requested_len = range.end - range.start;
        let requested_size = usize::try_from(requested_len)
            .map_err(|_| GpuError::Command("buffer readback size exceeds usize".to_string()))?;
        let copy_size = requested_len
            .checked_add(3)
            .map(|aligned| aligned & !3)
            .ok_or_else(|| GpuError::Command("buffer readback size overflows".to_string()))?;
        let copy_end = range
            .start
            .checked_add(copy_size)
            .ok_or_else(|| GpuError::Command("buffer readback range overflows".to_string()))?;
        if copy_end > source.size() {
            return Err(GpuError::Command(
                "unaligned buffer tail cannot be copied for readback".to_string(),
            ));
        }
        let staging = gpu.create_buffer(&BufferDescriptor::labeled(
            "buffer readback staging",
            copy_size,
            BufferUsages::COPY_DST | BufferUsages::MAP_READ,
        ))?;
        let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
            label: Some("buffer readback copy"),
        });
        encoder.copy_buffer_to_buffer(source, range.start, &staging, 0, copy_size);
        let submission = gpu.submit(encoder.finish())?;
        Ok(Self {
            copy: Some((staging, submission, copy_size)),
            requested_size,
        })
    }

    /// Wait for the copy submission and read the requested byte slice.
    pub(crate) async fn read(&self, gpu: &GpuDevice) -> Result<Vec<u8>, GpuError> {
        let Some((staging, submission, copy_size)) = self.copy.as_ref() else {
            return Ok(Vec::new());
        };
        let mut bytes = Vec::with_capacity(self.requested_size);
        gpu.map_buffer(staging, 0..*copy_size, Some(*submission), |mapped| {
            bytes.extend_from_slice(&mapped[..self.requested_size]);
        })
        .await?;
        Ok(bytes)
    }
}

/// A copy of a texture in a mappable staging buffer, its rows padded to
/// [`COPY_BYTES_PER_ROW_ALIGNMENT`]. The copy is encoded and submitted when
/// this is made, so whatever the caller does with the texture next, such as
/// presenting it, comes after the copy; reading waits for that submission.
pub(crate) struct TextureCopy {
    staging: Buffer,
    submission: SubmissionId,
    width: u32,
    height: u32,
    bytes_per_pixel: u32,
}

impl TextureCopy {
    /// Encode and submit a copy of `width` x `height` pixels (four bytes per
    /// pixel) from the origin of the first mip of `texture`.
    pub(crate) fn submit(gpu: &GpuDevice, texture: &Texture, width: u32, height: u32) -> Result<Self, GpuError> {
        Self::submit_with_bpp(gpu, texture, width, height, BYTES_PER_PIXEL)
    }

    /// Encode and submit a copy of `width` x `height` pixels at
    /// `bytes_per_pixel` bytes per pixel from the origin of the first mip of
    /// `texture`.
    pub(crate) fn submit_with_bpp(
        gpu: &GpuDevice,
        texture: &Texture,
        width: u32,
        height: u32,
        bytes_per_pixel: u32,
    ) -> Result<Self, GpuError> {
        if width == 0 || height == 0 || bytes_per_pixel == 0 {
            return Err(GpuError::Command(format!(
                "invalid texture readback dimensions {width}x{height} ({bytes_per_pixel} Bpp)"
            )));
        }
        let row_bytes = width.checked_mul(bytes_per_pixel).ok_or_else(|| {
            GpuError::Command(format!(
                "texture readback row size overflow for {width}x{height} ({bytes_per_pixel} Bpp)"
            ))
        })?;
        let padded_row_bytes = padded_plane_row_bytes(row_bytes).ok_or_else(|| {
            GpuError::Command(format!(
                "texture readback padded row size overflow for {width}x{height} ({bytes_per_pixel} Bpp)"
            ))
        })?;
        let staging_size = u64::from(padded_row_bytes)
            .checked_mul(u64::from(height))
            .ok_or_else(|| {
                GpuError::Command(format!(
                    "texture readback buffer size overflow for {width}x{height} ({bytes_per_pixel} Bpp)"
                ))
            })?;
        let staging = gpu.create_buffer(&BufferDescriptor::labeled(
            "read texture",
            staging_size,
            BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        ))?;
        let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
            label: Some("read texture"),
        });
        encoder.copy_texture_to_buffer(
            TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: Origin3d::default(),
                aspect: TextureAspect::All,
            },
            TexelCopyBufferInfo {
                buffer: &staging,
                layout: BufferDataLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_row_bytes),
                    rows_per_image: Some(height),
                },
            },
            Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        let submission = gpu.submit(encoder.finish())?;
        Ok(Self {
            staging,
            submission,
            width,
            height,
            bytes_per_pixel,
        })
    }

    pub(crate) fn width(&self) -> u32 {
        self.width
    }

    pub(crate) fn height(&self) -> u32 {
        self.height
    }

    pub(crate) fn bytes_per_pixel(&self) -> u32 {
        self.bytes_per_pixel
    }

    /// Wait for the copy, then write its row `n` at byte `n * row_stride` of
    /// `out`, which holds at least `height` such rows. `swap_red_blue` swaps
    /// the first and third byte of every 4-byte pixel, turning BGRA8 into RGBA8.
    pub(crate) async fn read_into(
        &self,
        gpu: &GpuDevice,
        out: &mut [u8],
        row_stride: usize,
        swap_red_blue: bool,
    ) -> Result<(), GpuError> {
        let row_bytes = (self.width as usize) * (self.bytes_per_pixel as usize);
        let padded_row_bytes = padded_plane_row_bytes(self.width * self.bytes_per_pixel)
            .expect("texture readback row bytes fit u32") as usize;
        let swap_rb = swap_red_blue && self.bytes_per_pixel == BYTES_PER_PIXEL;
        gpu.map_buffer(
            &self.staging,
            0..self.staging.size(),
            Some(self.submission),
            |rows: &[u8]| {
                unpad_rows(rows, padded_row_bytes, row_bytes, out, row_stride, swap_rb);
            },
        )
        .await
    }
}

/// Reads both planes of an NV12 exchange frame into tightly packed `(y, uv)`
/// byte vectors, then reports the readback submission as having sampled it.
pub fn read_exchange_nv12(
    consumer: &crate::texture_exchange::TextureConsumer,
    frame: &crate::texture_exchange::ExchangeFrame,
) -> Result<(Vec<u8>, Vec<u8>), GpuError> {
    use std::task::{Context, Poll, Waker};
    let gpu = consumer.gpu();
    if frame.device != gpu.id() {
        return Err(GpuError::Command(
            "cannot read back an NV12 frame belonging to another GPU device".to_owned(),
        ));
    }
    if !frame.is_nv12() {
        return Err(GpuError::Command("invalid NV12 exchange frame".to_owned()));
    }
    let (chroma, y_aspect, uv_aspect) = match &frame.view {
        crate::ExchangeView::TwoPlane { chroma, .. }
            if frame.texture.format() == acacia_rhi::TextureFormat::R8Unorm =>
        {
            (chroma.texture(), TextureAspect::All, TextureAspect::All)
        }
        _ => (&frame.texture, TextureAspect::Plane0, TextureAspect::Plane1),
    };
    let Some(layout) = nv12_readback_layout(frame.width, frame.height) else {
        return Err(GpuError::Command(format!(
            "invalid NV12 readback dimensions {}x{}",
            frame.width, frame.height
        )));
    };
    let staging = gpu.create_buffer(&BufferDescriptor::labeled(
        "read texture nv12",
        layout.total_bytes,
        BufferUsages::MAP_READ | BufferUsages::COPY_DST,
    ))?;
    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("read texture nv12"),
    });
    encoder.copy_texture_to_buffer(
        TexelCopyTextureInfo {
            texture: &frame.texture,
            mip_level: 0,
            origin: Origin3d::default(),
            aspect: y_aspect,
        },
        TexelCopyBufferInfo {
            buffer: &staging,
            layout: BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(layout.y_bytes_per_row),
                rows_per_image: Some(layout.height),
            },
        },
        Extent3d {
            width: layout.width,
            height: layout.height,
            depth_or_array_layers: 1,
        },
    );
    encoder.copy_texture_to_buffer(
        TexelCopyTextureInfo {
            texture: chroma,
            mip_level: 0,
            origin: Origin3d::default(),
            aspect: uv_aspect,
        },
        TexelCopyBufferInfo {
            buffer: &staging,
            layout: BufferDataLayout {
                offset: layout.chroma_offset,
                bytes_per_row: Some(layout.chroma_bytes_per_row),
                rows_per_image: Some(layout.chroma_height),
            },
        },
        Extent3d {
            width: layout.chroma_width,
            height: layout.chroma_height,
            depth_or_array_layers: 1,
        },
    );
    consumer.mark_lent(frame.generation);
    let submission = gpu.submit(encoder.finish())?;
    consumer.mark_sampled(frame.generation, submission);
    let mut planes = None;
    let mapped = {
        let mut map = std::pin::pin!(
            gpu.map_buffer(&staging, 0..layout.total_bytes, Some(submission), |bytes| {
                planes = Some(unpack_nv12_planes(layout, bytes));
            })
        );
        let mut context = Context::from_waker(Waker::noop());
        loop {
            match map.as_mut().poll(&mut context) {
                Poll::Ready(result) => break result,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    };
    mapped?;
    Ok(planes.expect("NV12 readback callback populated planes"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Nv12ReadbackLayout {
    width: u32,
    height: u32,
    chroma_width: u32,
    chroma_height: u32,
    y_bytes_per_row: u32,
    chroma_bytes_per_row: u32,
    chroma_offset: u64,
    total_bytes: u64,
}

fn nv12_readback_layout(width: u32, height: u32) -> Option<Nv12ReadbackLayout> {
    if width == 0 || height == 0 {
        return None;
    }
    let chroma_width = width.div_ceil(2);
    let chroma_height = height.div_ceil(2);
    let chroma_row_bytes = chroma_width.checked_mul(2)?;
    let y_bytes_per_row = padded_plane_row_bytes(width)?;
    let chroma_bytes_per_row = padded_plane_row_bytes(chroma_row_bytes)?;
    let chroma_offset = u64::from(y_bytes_per_row).checked_mul(u64::from(height))?;
    let chroma_bytes = u64::from(chroma_bytes_per_row).checked_mul(u64::from(chroma_height))?;
    let total_bytes = chroma_offset.checked_add(chroma_bytes)?;
    Some(Nv12ReadbackLayout {
        width,
        height,
        chroma_width,
        chroma_height,
        y_bytes_per_row,
        chroma_bytes_per_row,
        chroma_offset,
        total_bytes,
    })
}

fn padded_plane_row_bytes(row_bytes: u32) -> Option<u32> {
    row_bytes
        .checked_add(COPY_BYTES_PER_ROW_ALIGNMENT - 1)
        .map(|padded| (padded / COPY_BYTES_PER_ROW_ALIGNMENT) * COPY_BYTES_PER_ROW_ALIGNMENT)
}

fn unpack_nv12_planes(layout: Nv12ReadbackLayout, bytes: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let y_width = layout.width as usize;
    let y_stride = layout.y_bytes_per_row as usize;
    let mut y = vec![0; y_width * layout.height as usize];
    unpad_rows(
        &bytes[..layout.chroma_offset as usize],
        y_stride,
        y_width,
        &mut y,
        y_width,
        false,
    );

    let uv_width = (layout.chroma_width as usize) * 2;
    let uv_stride = layout.chroma_bytes_per_row as usize;
    let mut uv = vec![0; uv_width * layout.chroma_height as usize];
    unpad_rows(
        &bytes[layout.chroma_offset as usize..],
        uv_stride,
        uv_width,
        &mut uv,
        uv_width,
        false,
    );
    (y, uv)
}

/// Copy the first `row_bytes` of each `padded_row_bytes`-long row of `rows`
/// to `out`, `row_stride` bytes apart, swapping the first and third byte of
/// every pixel when `swap_red_blue` is set.
fn unpad_rows(
    rows: &[u8],
    padded_row_bytes: usize,
    row_bytes: usize,
    out: &mut [u8],
    row_stride: usize,
    swap_red_blue: bool,
) {
    if padded_row_bytes == row_stride && !swap_red_blue {
        out[..rows.len()].copy_from_slice(rows);
        return;
    }
    for (source, target) in rows.chunks_exact(padded_row_bytes).zip(out.chunks_mut(row_stride)) {
        let target = &mut target[..row_bytes];
        target.copy_from_slice(&source[..row_bytes]);
        if swap_red_blue {
            for pixel in target.as_chunks_mut::<{ BYTES_PER_PIXEL as usize }>().0 {
                pixel.swap(0, 2);
            }
        }
    }
}

#[cfg(test)]
#[path = "tests/readback/mod.rs"]
mod tests;
