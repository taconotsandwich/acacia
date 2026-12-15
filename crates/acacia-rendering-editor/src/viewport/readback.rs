macro_rules! world_view_visibility {
    ($test_visibility:vis) => {
use std::sync::mpsc::{self, TryRecvError};

use acacia_gpu::api::{CommandEncoderDescriptor, TexelCopyBufferInfo, TexelCopyTextureInfo, Texture};
use acacia_rhi::BufferDescriptor;
use acacia_gpu::{GpuDevice, GpuError};
use acacia_rhi::{
    BufferDataLayout, BufferUsages, COPY_BYTES_PER_ROW_ALIGNMENT, Extent3d, MemoryIntent, Origin3d, TextureAspect,
};

#[doc(hidden)]
$test_visibility struct PendingViewportReadback {
    receiver: mpsc::Receiver<Result<Vec<u8>, String>>,
    height: u32,
    padded_bytes_per_row: u32,
    unpadded_bytes_per_row: u32,
}

#[doc(hidden)]

pub fn opaque_black(width: u32, height: u32) -> Vec<u8> {
    let mut buf = vec![0u8; (width * height * 4) as usize];
    for px in buf.as_chunks_mut::<4>().0 {
        px[3] = 255;
    }
    buf
}

#[doc(hidden)]

$test_visibility fn poll_readback(
    pending_readback: &mut Option<PendingViewportReadback>,
    last_frame: &mut Vec<u8>,
    gpu: &GpuDevice,
) -> bool {
    if pending_readback.is_none() {
        return false;
    }
    if let Err(err) = gpu.poll() {
        tracing::warn!(target: "viewport", "gpu poll failed during readback: {err}");
    }
    finish_ready_readback(pending_readback, last_frame)
}

#[doc(hidden)]

$test_visibility fn finish_ready_readback(
    pending_readback: &mut Option<PendingViewportReadback>,
    last_frame: &mut Vec<u8>,
) -> bool {
    let Some(pending) = pending_readback.as_ref() else {
        return false;
    };
    let status = pending.receiver.try_recv();
    match status {
        Ok(Ok(bytes)) => {
            let pending = pending_readback.take().expect("pending readback");
            if let Some(frame) = finish_texture_readback(pending, &bytes) {
                *last_frame = frame;
                true
            } else {
                false
            }
        }
        Ok(Err(err)) => {
            tracing::warn!(target: "viewport", "gpu readback failed: {err}");
            *pending_readback = None;
            false
        }
        Err(TryRecvError::Disconnected) => {
            tracing::warn!(target: "viewport", "gpu readback channel disconnected");
            *pending_readback = None;
            false
        }
        Err(TryRecvError::Empty) => false,
    }
}

#[doc(hidden)]

$test_visibility fn start_texture_readback(
    gpu: &GpuDevice,
    texture: &Texture,
    width: u32,
    height: u32,
) -> Result<PendingViewportReadback, GpuError> {
    const BYTES_PER_PIXEL: u32 = 4;

    let unpadded_bytes_per_row = width * BYTES_PER_PIXEL;
    let padded_bytes_per_row = unpadded_bytes_per_row.div_ceil(COPY_BYTES_PER_ROW_ALIGNMENT)
        * COPY_BYTES_PER_ROW_ALIGNMENT;
    let readback_size = u64::from(padded_bytes_per_row) * u64::from(height);

    let staging = gpu.create_buffer(
        &BufferDescriptor::labeled(
            "editor_viewport_async_readback",
            readback_size,
            BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        )
        .with_memory(MemoryIntent::CpuReadback),
    )?;

    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("editor_viewport_async_readback"),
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
                bytes_per_row: Some(padded_bytes_per_row),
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

    let (sender, receiver) = mpsc::channel();
    let readback_gpu = gpu.clone();
    std::thread::Builder::new()
        .name("acacia-editor-readback".to_string())
        .spawn(move || {
            let result = pollster::block_on(readback_gpu.read_buffer(
                &staging,
                0..readback_size,
                Some(submission),
            ))
            .map_err(|err| err.to_string());
            let _ = sender.send(result);
        })
        .map_err(|err| GpuError::Command(format!("failed to spawn viewport readback: {err}")))?;

    Ok(PendingViewportReadback {
        receiver,
        height,
        padded_bytes_per_row,
        unpadded_bytes_per_row,
    })
}

#[doc(hidden)]

$test_visibility fn finish_texture_readback(pending: PendingViewportReadback, bytes: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity((pending.unpadded_bytes_per_row * pending.height) as usize);
    for row in 0..pending.height as usize {
        let start = row * pending.padded_bytes_per_row as usize;
        let end = start + pending.unpadded_bytes_per_row as usize;
        let row = bytes.get(start..end)?;
        out.extend_from_slice(row);
    }
    if is_debug_magenta_contaminated(&out) || is_transparent_frame(&out) {
        None
    } else {
        Some(out)
    }
}

#[doc(hidden)]

$test_visibility fn is_debug_magenta_contaminated(bytes: &[u8]) -> bool {
    let mut total = 0usize;
    let mut magenta = 0usize;
    for px in bytes.as_chunks::<4>().0 {
        total += 1;
        if px[0] >= 240 && px[1] <= 16 && px[2] >= 240 && px[3] >= 240 {
            magenta += 1;
        }
    }
    total > 0 && magenta * 100 >= total * 5
}

#[doc(hidden)]

$test_visibility fn is_transparent_frame(bytes: &[u8]) -> bool {
    let mut total = 0usize;
    for px in bytes.as_chunks::<4>().0 {
        total += 1;
        if px[3] > 4 {
            return false;
        }
    }
    total > 0
}

#[doc(hidden)]

$test_visibility fn contain_rgba_nearest(
    source: &[u8],
    source_width: u32,
    source_height: u32,
    target_width: u32,
    target_height: u32,
) -> Option<Vec<u8>> {
    if source_width == 0 || source_height == 0 || target_width == 0 || target_height == 0 {
        return None;
    }
    if source.len() != (source_width as usize * source_height as usize * 4) {
        return None;
    }

    let target_is_wider =
        target_width as u64 * source_height as u64 > target_height as u64 * source_width as u64;
    let (fit_width, fit_height) = if target_is_wider {
        (
            ((target_height as u64 * source_width as u64) / source_height as u64)
                .max(1)
                .min(target_width as u64) as u32,
            target_height,
        )
    } else {
        (
            target_width,
            ((target_width as u64 * source_height as u64) / source_width as u64)
                .max(1)
                .min(target_height as u64) as u32,
        )
    };
    let offset_x = (target_width - fit_width) / 2;
    let offset_y = (target_height - fit_height) / 2;

    let mut out = vec![0; target_width as usize * target_height as usize * 4];
    for px in out.as_chunks_mut::<4>().0 {
        px.copy_from_slice(&[0, 0, 0, 255]);
    }
    for y in 0..fit_height {
        let sy = (y as u64 * source_height as u64 / fit_height as u64) as usize;
        for x in 0..fit_width {
            let sx = (x as u64 * source_width as u64 / fit_width as u64) as usize;
            let src = (sy * source_width as usize + sx) * 4;
            let dst =
                ((y + offset_y) as usize * target_width as usize + (x + offset_x) as usize) * 4;
            out[dst..dst + 4].copy_from_slice(&source[src..src + 4]);
        }
    }
    Some(out)
}
    };
}

#[cfg(feature = "test-support")]
world_view_visibility!(pub);
#[cfg(not(feature = "test-support"))]
world_view_visibility!(pub(crate));

#[cfg(all(test, feature = "test-support"))]
pub(super) fn is_debug_magenta_frame(bytes: &[u8]) -> bool {
    let mut total = 0usize;
    let mut magenta = 0usize;
    for px in bytes.as_chunks::<4>().0 {
        total += 1;
        if px[0] >= 240 && px[1] <= 16 && px[2] >= 240 && px[3] >= 240 {
            magenta += 1;
        }
    }
    total > 0 && magenta * 100 >= total * 98
}
