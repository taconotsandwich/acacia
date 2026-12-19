use std::ptr;
use std::slice;
use std::sync::Arc;

use acacia_video::{FramePayload, Yuv420Planes};
use objc2_core_foundation::{CFRetained, CFType};

use acacia_video::{ColorMatrix, ColorPrimaries, ColorRange, FrameColor, TransferFunction, VideoError};

use super::bindings as b;

const NV12_VIDEO_RANGE: u32 = u32::from_be_bytes(*b"420v");
const NV12_FULL_RANGE: u32 = u32::from_be_bytes(*b"420f");
const READ_ONLY_LOCK: u64 = 1;

pub(crate) struct RawFrame {
    pub(crate) payload: FramePayload,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) color: FrameColor,
    pub(crate) pts: Option<f64>,
    pub(crate) duration: Option<f64>,
}

struct PixelBuffer(CFRetained<CFType>);

// SAFETY: Only a completed decoder output can construct this wrapper. Its
// retained reference prevents the pool from overwriting the image. Metal
// only samples it, and the CPU fallback locks it read-only before access.
unsafe impl Send for PixelBuffer {}
// SAFETY: Shared owners only hold the image alive until GPU retirement.
// No writable base address or mutable CF reference is exposed.
unsafe impl Sync for PixelBuffer {}

pub(super) struct DecodedImage {
    pixel: Arc<PixelBuffer>,
    pts: Option<f64>,
    duration: Option<f64>,
}

impl DecodedImage {
    /// # Safety
    /// The callback must lend a live, non-null CVPixelBuffer.
    pub(super) unsafe fn retain(buffer: b::CVImageBufferRef, pts: Option<f64>, duration: Option<f64>) -> Self {
        // SAFETY: The callback checked for null and the buffer is a live CF object.
        let pixel = unsafe { CFRetained::retain(ptr::NonNull::new_unchecked(buffer.cast())) };
        Self {
            pixel: Arc::new(PixelBuffer(pixel)),
            pts,
            duration,
        }
    }

    pub(super) fn into_frame(self, gpu: Option<&acacia_gpu::GpuDevice>) -> Result<RawFrame, VideoError> {
        let buffer = super::cf_ptr(&self.pixel.0);
        // SAFETY: CoreVideo permits metadata reads without locking pixel storage.
        // The retained buffer stays alive through the import or planar copy.
        let (width, height, format, planes) = unsafe {
            (
                b::cv_pixel_buffer_get_width(buffer),
                b::cv_pixel_buffer_get_height(buffer),
                b::cv_pixel_buffer_get_pixel_format_type(buffer),
                b::cv_pixel_buffer_get_plane_count(buffer),
            )
        };
        let range = validate_header(format, planes)?;
        let color = frame_color(buffer, range, width, height)?;
        let width = u32::try_from(width).map_err(|_| VideoError::Decode("pixel width exceeds u32".into()))?;
        let height = u32::try_from(height).map_err(|_| VideoError::Decode("pixel height exceeds u32".into()))?;
        #[cfg(target_os = "macos")]
        let imported = gpu.and_then(|gpu| self.import(gpu, width, height));
        #[cfg(not(target_os = "macos"))]
        let imported = {
            let _ = gpu;
            None
        };
        let payload = match imported {
            Some(frame) => FramePayload::GpuNv12(frame),
            None => {
                let lock = PixelLock::new(buffer)?;
                let planes = copy_locked(buffer, width as usize, height as usize)?;
                lock.unlock()?;
                FramePayload::Yuv420Planar(planes)
            }
        };
        Ok(RawFrame {
            payload,
            width,
            height,
            color,
            pts: self.pts,
            duration: self.duration,
        })
    }

    #[cfg(target_os = "macos")]
    fn import(&self, gpu: &acacia_gpu::GpuDevice, width: u32, height: u32) -> Option<acacia_video::GpuNv12Frame> {
        // SAFETY: The pixel buffer owns the borrowed surface for this entire call.
        let surface = unsafe { b::cv_pixel_buffer_get_io_surface(super::cf_ptr(&self.pixel.0)) };
        if surface.is_null() {
            return None;
        }
        // SAFETY: The surface is live. Create transfers one send right on success.
        let name = unsafe { b::io_surface_create_mach_port(surface) };
        if name == 0 {
            return None;
        }
        // SAFETY: Only this guard takes the user reference returned by Create.
        let port = unsafe { acacia_rhi::MachSendRight::from_raw(name) };
        let (frame, consumer) = gpu.import_nv12_surface(&port, self.pixel.clone(), width, height).ok()?;
        Some(acacia_video::GpuNv12Frame { frame, consumer })
    }
}

fn copy_locked(buffer: b::CVImageBufferRef, width: usize, height: usize) -> Result<Yuv420Planes, VideoError> {
    // SAFETY: The validated buffer is 420v with exactly two planes, so indices
    // zero and one are in range while PixelLock keeps their storage accessible.
    let layout = unsafe {
        Layout {
            width,
            height,
            y_width: b::cv_pixel_buffer_get_width_of_plane(buffer, 0),
            y_height: b::cv_pixel_buffer_get_height_of_plane(buffer, 0),
            uv_width: b::cv_pixel_buffer_get_width_of_plane(buffer, 1),
            uv_height: b::cv_pixel_buffer_get_height_of_plane(buffer, 1),
            y_stride: b::cv_pixel_buffer_get_bytes_per_row_of_plane(buffer, 0),
            uv_stride: b::cv_pixel_buffer_get_bytes_per_row_of_plane(buffer, 1),
            y_base: b::cv_pixel_buffer_get_base_address_of_plane(buffer, 0),
            uv_base: b::cv_pixel_buffer_get_base_address_of_plane(buffer, 1),
        }
    };
    layout.validate()?;

    let mut y = reserving_vec(layout.width.checked_mul(layout.height), "luma")?;
    let mut u = reserving_vec(layout.uv_width.checked_mul(layout.uv_height), "Cb chroma")?;
    let mut v = reserving_vec(layout.uv_width.checked_mul(layout.uv_height), "Cr chroma")?;
    copy_plane(layout.y_base, layout.y_stride, layout.width, layout.height, &mut y)?;
    copy_chroma(&layout, &mut u, &mut v)?;

    Ok(Yuv420Planes {
        y,
        u,
        v,
        y_stride: width,
        uv_stride: width.div_ceil(2),
    })
}

struct Layout {
    width: usize,
    height: usize,
    y_width: usize,
    y_height: usize,
    uv_width: usize,
    uv_height: usize,
    y_stride: usize,
    uv_stride: usize,
    y_base: *const u8,
    uv_base: *const u8,
}

impl Layout {
    fn validate(&self) -> Result<(), VideoError> {
        let uv_width = self.width.div_ceil(2);
        let uv_height = self.height.div_ceil(2);
        if self.y_width != self.width
            || self.y_height != self.height
            || self.uv_width != uv_width
            || self.uv_height != uv_height
        {
            return Err(VideoError::Decode(format!(
                "VideoToolbox returned invalid 420v plane dimensions: Y {}x{}, CbCr {}x{} for {}x{}",
                self.y_width, self.y_height, self.uv_width, self.uv_height, self.width, self.height
            )));
        }
        let uv_row_bytes = uv_width
            .checked_mul(2)
            .ok_or_else(|| VideoError::Decode("420v chroma row size overflow".into()))?;
        if self.y_stride < self.width || self.uv_stride < uv_row_bytes {
            return Err(VideoError::Decode(format!(
                "VideoToolbox returned invalid 420v strides: Y {}, CbCr {}",
                self.y_stride, self.uv_stride
            )));
        }
        if self.y_base.is_null() || self.uv_base.is_null() {
            return Err(VideoError::Decode(
                "VideoToolbox returned a 420v plane without CPU-accessible storage".into(),
            ));
        }
        Ok(())
    }
}

/// Accept an NV12 buffer and report the sample range its format states.
///
/// The session asks for either NV12 format and lets VideoToolbox pick the one
/// the stream is already in, because the alternative -- naming one -- makes
/// VideoToolbox rescale samples whenever the stream is in the other, and
/// rescaled samples are not the ones the reference decoder produced. Which
/// format arrived is therefore the answer to what range the picture is in.
fn validate_header(format: u32, plane_count: usize) -> Result<ColorRange, VideoError> {
    let range = match format {
        NV12_VIDEO_RANGE => ColorRange::Limited,
        NV12_FULL_RANGE => ColorRange::Full,
        other => {
            return Err(VideoError::Decode(format!(
                "VideoToolbox returned pixel format 0x{other:08x}, expected 420v or 420f"
            )));
        }
    };
    if plane_count != 2 {
        return Err(VideoError::Decode(format!(
            "VideoToolbox returned {plane_count} planes for NV12, expected 2"
        )));
    }
    Ok(range)
}

fn reserving_vec(length: Option<usize>, plane: &str) -> Result<Vec<u8>, VideoError> {
    let length = length.ok_or_else(|| VideoError::Decode(format!("{plane} plane size overflow")))?;
    let mut output = Vec::new();
    output
        .try_reserve_exact(length)
        .map_err(|_| VideoError::Decode(format!("{plane} plane allocation is too large")))?;
    Ok(output)
}

fn copy_plane(
    base: *const u8,
    stride: usize,
    width: usize,
    height: usize,
    output: &mut Vec<u8>,
) -> Result<(), VideoError> {
    let span = plane_span(stride, width, height)?;
    // SAFETY: Layout validation proved each visible row fits its stride, and a
    // locked CVPixelBuffer guarantees the base address spans all declared rows.
    let source = unsafe { slice::from_raw_parts(base, span) };
    for row in 0..height {
        let start = row * stride;
        output.extend_from_slice(&source[start..start + width]);
    }
    Ok(())
}

fn copy_chroma(layout: &Layout, u: &mut Vec<u8>, v: &mut Vec<u8>) -> Result<(), VideoError> {
    let row_bytes = layout
        .uv_width
        .checked_mul(2)
        .ok_or_else(|| VideoError::Decode("420v chroma row size overflow".into()))?;
    let span = plane_span(layout.uv_stride, row_bytes, layout.uv_height)?;
    // SAFETY: Layout validation proved each interleaved chroma row fits its
    // byte stride, and the locked buffer spans every declared chroma row.
    let source = unsafe { slice::from_raw_parts(layout.uv_base, span) };
    for row in 0..layout.uv_height {
        let start = row * layout.uv_stride;
        let samples = &source[start..start + row_bytes];
        for pair in samples.as_chunks::<2>().0 {
            u.push(pair[0]);
            v.push(pair[1]);
        }
    }
    Ok(())
}

fn plane_span(stride: usize, row_bytes: usize, height: usize) -> Result<usize, VideoError> {
    if height == 0 {
        return Ok(0);
    }
    stride
        .checked_mul(height - 1)
        .and_then(|prefix| prefix.checked_add(row_bytes))
        .ok_or_else(|| VideoError::Decode("NV12 plane address range overflow".into()))
}

fn frame_color(
    buffer: b::CVImageBufferRef,
    range: ColorRange,
    width: usize,
    height: usize,
) -> Result<FrameColor, VideoError> {
    // SAFETY: CoreVideo exports these immutable attachment keys for the process
    // lifetime, and the borrowed pixel buffer remains live in this callback.
    let (matrix_key, primaries_key, transfer_key) = unsafe {
        (
            b::CV_IMAGE_BUFFER_YCBCR_MATRIX_KEY,
            b::CV_IMAGE_BUFFER_COLOR_PRIMARIES_KEY,
            b::CV_IMAGE_BUFFER_TRANSFER_FUNCTION_KEY,
        )
    };
    let matrix_code = attachment_code(buffer, matrix_key, b::cv_ycbcr_matrix_code_point);
    let matrix = match matrix_code {
        Some(4..=7) => ColorMatrix::Bt601,
        None | Some(2) if width < 1280 && height <= 576 => ColorMatrix::Bt601,
        _ => ColorMatrix::Bt709,
    };
    let primaries = match attachment_code(buffer, primaries_key, b::cv_color_primaries_code_point) {
        Some(4..=7 | 22) => ColorPrimaries::Bt601,
        Some(9) => ColorPrimaries::Bt2020,
        _ => ColorPrimaries::Bt709,
    };
    let transfer = match attachment_code(
        buffer,
        transfer_key,
        b::cv_transfer_function_code_point,
    ) {
        Some(16) => {
            return Err(VideoError::Unsupported(
                "high dynamic range video is not supported: this source signals the SMPTE ST 2084 (PQ) transfer function, which carries absolute luminance an SDR surface cannot show".into(),
            ))
        }
        Some(18) => {
            return Err(VideoError::Unsupported(
                "high dynamic range video is not supported: this source signals the ARIB STD-B67 (HLG) transfer function, which carries absolute luminance an SDR surface cannot show".into(),
            ))
        }
        Some(4) => TransferFunction::Gamma22,
        Some(5) => TransferFunction::Gamma28,
        Some(8) => TransferFunction::Linear,
        _ => TransferFunction::Srgb,
    };
    Ok(FrameColor {
        matrix,
        range,
        primaries,
        transfer,
    })
}

fn attachment_code(
    buffer: b::CVImageBufferRef,
    key: b::CFStringRef,
    decode: unsafe extern "C" fn(b::CFStringRef) -> i32,
) -> Option<i32> {
    // SAFETY: The callback owns a live pixel buffer and key is an immutable
    // framework CFString. The borrowed attachment is decoded before return.
    let value = unsafe { b::cv_buffer_get_attachment(buffer, key, ptr::null_mut()) };
    if value.is_null() {
        return None;
    }
    // SAFETY: CoreVideo attached this value for the named colour key, whose
    // contract requires a CFString accepted by the corresponding decoder.
    Some(unsafe { decode(value) })
}

struct PixelLock {
    buffer: b::CVImageBufferRef,
    locked: bool,
}

impl PixelLock {
    fn new(buffer: b::CVImageBufferRef) -> Result<Self, VideoError> {
        // SAFETY: The output callback lends a live CVPixelBuffer for its entire
        // invocation, and READ_ONLY_LOCK matches the CPU accesses made here.
        let status = unsafe { b::cv_pixel_buffer_lock_base_address(buffer, READ_ONLY_LOCK) };
        if status != 0 {
            return Err(VideoError::Decode(format!(
                "lock VideoToolbox 420v pixel buffer failed with CVReturn {status}"
            )));
        }
        Ok(Self { buffer, locked: true })
    }

    fn unlock(mut self) -> Result<(), VideoError> {
        // SAFETY: This guard successfully locked the same live CVPixelBuffer
        // with READ_ONLY_LOCK and has not unlocked it yet.
        let status = unsafe { b::cv_pixel_buffer_unlock_base_address(self.buffer, READ_ONLY_LOCK) };
        self.locked = false;
        if status == 0 {
            Ok(())
        } else {
            Err(VideoError::Decode(format!(
                "unlock VideoToolbox 420v pixel buffer failed with CVReturn {status}"
            )))
        }
    }
}

impl Drop for PixelLock {
    fn drop(&mut self) {
        if self.locked {
            // SAFETY: This is the unwind/error fallback for the successful lock
            // held by this guard, using the identical read-only flag.
            unsafe {
                b::cv_pixel_buffer_unlock_base_address(self.buffer, READ_ONLY_LOCK);
            }
        }
    }
}
