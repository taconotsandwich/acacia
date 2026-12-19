mod bindings;
mod pixel;

use std::collections::VecDeque;
use std::ffi::c_void;
use std::ptr::{self, NonNull};
use std::sync::{Mutex, MutexGuard};

use acacia_video::VideoError;
use objc2_core_foundation::{CFArray, CFBoolean, CFData, CFDictionary, CFNumber, CFRetained, CFString, CFType};

use self::bindings as b;

pub(crate) use self::pixel::RawFrame;

const AV1_CODEC_TYPE: u32 = u32::from_be_bytes(*b"av01");
const NV12_VIDEO_RANGE: i32 = i32::from_be_bytes(*b"420v");
const NV12_FULL_RANGE: i32 = i32::from_be_bytes(*b"420f");
const CM_BLOCK_BUFFER_ASSURE_MEMORY_NOW: u32 = 1;
const CM_TIME_VALID: u32 = 1;
const CM_TIME_SCALE: i32 = 1_000_000;

pub(crate) fn is_av1_hardware_decode_supported() -> bool {
    // SAFETY: This process is linked to VideoToolbox, and the fourcc is the
    // public kCMVideoCodecType_AV1 value accepted by this side-effect-free probe.
    unsafe { b::vt_is_hardware_decode_supported(AV1_CODEC_TYPE) != 0 }
}

pub(crate) struct Session {
    raw: CFRetained<CFType>,
    format: CFRetained<CFType>,
    output: Box<OutputState>,
    gpu: Option<acacia_gpu::GpuDevice>,
}

// SAFETY: A Session is owned and called by one decoder thread at a time. The
// only native callback state that can be reached from another thread is behind
// OutputState's Mutex, and Drop invalidates the native session before freeing it.
unsafe impl Send for Session {}

impl Session {
    pub(crate) fn new(
        width: u32,
        height: u32,
        configuration: &[u8],
        gpu: Option<acacia_gpu::GpuDevice>,
    ) -> Result<Self, VideoError> {
        let format = format_description(width, height, configuration)?;
        let decoder_specification = hardware_decoder_specification();
        let image_attributes = image_buffer_attributes();
        let output = Box::<OutputState>::default();
        let callback = b::VTDecompressionOutputCallbackRecord {
            callback: Some(output_callback),
            refcon: (&*output as *const OutputState).cast_mut().cast(),
        };
        let mut raw = ptr::null_mut();
        // SAFETY: Every CF argument is live for this call, the callback record
        // points to a heap allocation that Session keeps stable until invalidate,
        // and `raw` is a valid Create Rule output slot.
        let status = unsafe {
            b::vt_decompression_session_create(
                ptr::null(),
                cf_ptr(&format),
                cf_ptr(&decoder_specification),
                cf_ptr(&image_attributes),
                &callback,
                &mut raw,
            )
        };
        check_status(status, "create VideoToolbox AV1 decompression session")?;
        // SAFETY: a successful create wrote a session whose Create Rule reference is now ours.
        let raw = unsafe { adopt(raw) }.ok_or_else(|| {
            VideoError::Decode("create VideoToolbox AV1 decompression session returned no session".into())
        })?;

        // VideoToolbox retains what it needs from both dictionaries before the
        // create call returns. Their Create Rule references are released here;
        // the format stays owned because each sample buffer also refers to it.
        Ok(Self {
            raw,
            format,
            output,
            gpu,
        })
    }

    pub(crate) fn decode(
        &mut self,
        bytes: &[u8],
        pts: Option<f64>,
        duration: Option<f64>,
    ) -> Result<Vec<Result<RawFrame, VideoError>>, VideoError> {
        let sample = self.sample_buffer(bytes, pts, duration)?;
        // SAFETY: The session and sample are live CF objects of the required
        // types. Clearing both decode flags makes the callback complete before
        // this call returns, so releasing the sample immediately afterwards is
        // sound even though its compressed bytes are owned by the block buffer.
        let status = unsafe {
            b::vt_decompression_session_decode_frame(
                cf_ptr(&self.raw),
                cf_ptr(&sample),
                0,
                ptr::null_mut(),
                ptr::null_mut(),
            )
        };
        check_status(status, "decode VideoToolbox AV1 sample")?;
        Ok(self.take_outputs())
    }

    pub(crate) fn finish(&mut self) -> Result<Vec<Result<RawFrame, VideoError>>, VideoError> {
        // SAFETY: The live session is exclusively owned here. This call also
        // finishes delayed frames and waits until every callback has completed.
        let status = unsafe { b::vt_decompression_session_wait_for_asynchronous_frames(cf_ptr(&self.raw)) };
        check_status(status, "finish delayed VideoToolbox AV1 frames")?;
        Ok(self.take_outputs())
    }

    pub(crate) fn flush(&mut self) -> Result<(), VideoError> {
        // SAFETY: The live session is exclusively owned here. VideoToolbox's
        // wait operation first finishes the delayed-picture buffer, then waits
        // for every asynchronous callback. Clearing only after it returns
        // discards both delayed and in-flight pre-seek output, so none can
        // arrive after the queue is cleared.
        let status = unsafe { b::vt_decompression_session_wait_for_asynchronous_frames(cf_ptr(&self.raw)) };
        self.locked_outputs().clear();
        check_status(status, "flush VideoToolbox AV1 decompression session")
    }

    fn sample_buffer(
        &self,
        bytes: &[u8],
        pts: Option<f64>,
        duration: Option<f64>,
    ) -> Result<CFRetained<CFType>, VideoError> {
        if bytes.is_empty() {
            return Err(VideoError::Decode("VideoToolbox received an empty AV1 packet".into()));
        }

        let mut block = ptr::null_mut();
        // SAFETY: `block` is a valid Create Rule output slot. A null memory
        // block asks CoreMedia to allocate `bytes.len()` bytes with its default
        // allocator before this call returns.
        let status = unsafe {
            b::cm_block_buffer_create_with_memory_block(
                ptr::null(),
                ptr::null_mut(),
                bytes.len(),
                ptr::null(),
                ptr::null(),
                0,
                bytes.len(),
                CM_BLOCK_BUFFER_ASSURE_MEMORY_NOW,
                &mut block,
            )
        };
        check_status(status, "allocate CoreMedia AV1 block buffer")?;
        // SAFETY: a successful create wrote a block buffer whose Create Rule reference is now ours.
        let block = unsafe { adopt(block) }.ok_or_else(|| no_object("allocate CoreMedia AV1 block buffer"))?;

        // SAFETY: CoreMedia allocated a writable block of exactly bytes.len()
        // bytes, and the source slice remains live for the duration of the copy.
        let status =
            unsafe { b::cm_block_buffer_replace_data_bytes(bytes.as_ptr().cast(), cf_ptr(&block), 0, bytes.len()) };
        check_status(status, "copy AV1 packet into CoreMedia block buffer")?;

        let timing = b::CMSampleTimingInfo {
            duration: cm_time(duration),
            presentation_time_stamp: cm_time(pts),
            decode_time_stamp: invalid_cm_time(),
        };
        let sample_size = bytes.len();
        let mut sample = ptr::null_mut();
        // SAFETY: The block and format are live, the single timing and size
        // entries match the declared single sample, and `sample` is a valid
        // Create Rule output slot. CMSampleBuffer retains the block and format.
        let status = unsafe {
            b::cm_sample_buffer_create_ready(
                ptr::null(),
                cf_ptr(&block),
                cf_ptr(&self.format),
                1,
                1,
                &timing,
                1,
                &sample_size,
                &mut sample,
            )
        };
        check_status(status, "create CoreMedia AV1 sample buffer")?;
        // SAFETY: a successful create wrote a sample buffer whose Create Rule reference is now ours.
        unsafe { adopt(sample) }.ok_or_else(|| no_object("create CoreMedia AV1 sample buffer"))
    }

    fn take_outputs(&self) -> Vec<Result<RawFrame, VideoError>> {
        let outputs = std::mem::take(&mut *self.locked_outputs());
        outputs
            .into_iter()
            .map(|output| output.and_then(|image| image.into_frame(self.gpu.as_ref())))
            .collect()
    }

    fn locked_outputs(&self) -> MutexGuard<'_, VecDeque<Result<pixel::DecodedImage, VideoError>>> {
        self.output
            .frames
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: `raw` is this Session's live decompression session. Invalidate ends every
        // callback before the fields drop, so `raw` releases the session first, and only then may
        // Rust drop the retained format description and the callback state.
        unsafe { b::vt_decompression_session_invalidate(cf_ptr(&self.raw)) }
    }
}

#[derive(Default)]
struct OutputState {
    frames: Mutex<VecDeque<Result<pixel::DecodedImage, VideoError>>>,
}

unsafe extern "C" fn output_callback(
    refcon: *mut c_void,
    _source_frame_refcon: *mut c_void,
    status: b::OSStatus,
    _info_flags: u32,
    image_buffer: b::CVImageBufferRef,
    pts: b::CMTime,
    duration: b::CMTime,
) {
    let Some(state) = NonNull::new(refcon.cast::<OutputState>()) else {
        return;
    };
    let result = if status != 0 {
        Err(status_error("VideoToolbox AV1 output callback", status))
    } else if image_buffer.is_null() {
        Err(VideoError::Decode(
            "VideoToolbox AV1 output callback returned no pixel buffer".into(),
        ))
    } else {
        // SAFETY: VideoToolbox lends this non-null CVPixelBuffer for the callback.
        // The retained copy crosses the callback boundary, never the borrowed pointer.
        Ok(unsafe { pixel::DecodedImage::retain(image_buffer, cm_time_seconds(pts), cm_time_seconds(duration)) })
    };
    // SAFETY: Session supplied this pointer from its stable Box<OutputState>,
    // and VideoToolbox cannot invoke the callback after Session invalidates it.
    let state = unsafe { state.as_ref() };
    state
        .frames
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .push_back(result);
}

fn format_description(width: u32, height: u32, configuration: &[u8]) -> Result<CFRetained<CFType>, VideoError> {
    let atom_name = CFString::from_static_str("av1C");
    let record = CFData::from_bytes(configuration);
    let atoms = CFDictionary::from_slices(&[&*atom_name], &[&*record]);
    // SAFETY: CoreMedia defines this key before any code of this process runs and never writes it.
    let extension_key = unsafe { b::CM_EXTENSION_SAMPLE_DESCRIPTION_ATOMS };
    let extensions = CFDictionary::from_slices(&[extension_key], &[&*atoms]);

    let width = i32::try_from(width)
        .map_err(|_| VideoError::Unsupported("AV1 coded width exceeds VideoToolbox limits".into()))?;
    let height = i32::try_from(height)
        .map_err(|_| VideoError::Unsupported("AV1 coded height exceeds VideoToolbox limits".into()))?;
    let mut format = ptr::null_mut();
    // SAFETY: The dimensions and AV1 fourcc are valid, the extension dictionary
    // owns its nested values, and `format` is a valid Create Rule output slot.
    // CoreMedia deep-copies the extensions before returning.
    let status = unsafe {
        b::cm_video_format_description_create(
            ptr::null(),
            AV1_CODEC_TYPE,
            width,
            height,
            cf_ptr(&extensions),
            &mut format,
        )
    };
    check_status(status, "create AV1 CoreMedia format description")?;
    // SAFETY: a successful create wrote a format description whose Create Rule reference is now
    // ours.
    unsafe { adopt(format) }.ok_or_else(|| no_object("create AV1 CoreMedia format description"))
}

fn hardware_decoder_specification() -> CFRetained<CFDictionary<CFString, CFBoolean>> {
    // The exported key is unavailable before iOS and tvOS 17, while the
    // documented CFString value works through the dictionary's value equality
    // without creating a launch-time dependency on that newer global.
    let key = CFString::from_static_str("RequireHardwareAcceleratedVideoDecoder");
    CFDictionary::from_slices(&[&*key], &[CFBoolean::new(true)])
}

/// Ask for NV12 in whichever sample range the stream already carries.
///
/// Naming a single pixel format makes VideoToolbox convert anything that
/// arrives in the other one, and a video-range buffer converted from full-range
/// media no longer holds the samples the bitstream coded: black clamps to 16
/// and white to 235, so the picture stops matching the reference decoder and
/// the loss is not recoverable downstream. Offering both lets the hardware hand
/// back what it decoded, and the format that arrives tells the frame path which
/// range it is in.
fn image_buffer_attributes() -> CFRetained<CFDictionary<CFString, CFType>> {
    let formats =
        CFArray::from_retained_objects(&[CFNumber::new_i32(NV12_VIDEO_RANGE), CFNumber::new_i32(NV12_FULL_RANGE)]);
    let io_surface_properties = CFDictionary::<CFString, CFType>::empty();
    // SAFETY: CoreVideo defines these keys before any code of this process runs and never writes
    // them.
    let keys = unsafe {
        [
            b::CV_PIXEL_BUFFER_PIXEL_FORMAT_TYPE_KEY,
            b::CV_PIXEL_BUFFER_IO_SURFACE_PROPERTIES_KEY,
            b::CV_PIXEL_BUFFER_METAL_COMPATIBILITY_KEY,
        ]
    };
    let values: [&CFType; 3] = [&formats, &io_surface_properties, CFBoolean::new(true)];
    CFDictionary::from_slices(&keys, &values)
}

/// The pointer a hand-bound CoreMedia, CoreVideo, or VideoToolbox call takes for `object`.
fn cf_ptr(object: &CFType) -> *mut c_void {
    ptr::from_ref(object).cast_mut().cast()
}

/// Own the Create Rule reference a CoreMedia or VideoToolbox call wrote to `raw`.
///
/// # Safety
///
/// `raw` is null or a CF object whose one Create Rule reference passes to the result.
unsafe fn adopt(raw: *mut c_void) -> Option<CFRetained<CFType>> {
    // SAFETY: the caller passes the reference to the result, which releases it once.
    NonNull::new(raw.cast()).map(|raw| unsafe { CFRetained::from_raw(raw) })
}

fn no_object(operation: &str) -> VideoError {
    VideoError::Decode(format!("{operation} returned no object"))
}

fn cm_time(seconds: Option<f64>) -> b::CMTime {
    let Some(seconds) = seconds.filter(|seconds| seconds.is_finite()) else {
        return invalid_cm_time();
    };
    let ticks = seconds * f64::from(CM_TIME_SCALE);
    if ticks < i64::MIN as f64 || ticks > i64::MAX as f64 {
        return invalid_cm_time();
    }
    b::CMTime {
        value: ticks.round() as i64,
        timescale: CM_TIME_SCALE,
        flags: CM_TIME_VALID,
        epoch: 0,
    }
}

fn cm_time_seconds(time: b::CMTime) -> Option<f64> {
    if time.flags & CM_TIME_VALID == 0 || time.timescale == 0 {
        return None;
    }
    Some(time.value as f64 / f64::from(time.timescale)).filter(|seconds| seconds.is_finite())
}

const fn invalid_cm_time() -> b::CMTime {
    b::CMTime {
        value: 0,
        timescale: 0,
        flags: 0,
        epoch: 0,
    }
}

fn check_status(status: b::OSStatus, operation: &str) -> Result<(), VideoError> {
    if status == 0 {
        Ok(())
    } else {
        Err(status_error(operation, status))
    }
}

fn status_error(operation: &str, status: b::OSStatus) -> VideoError {
    VideoError::Decode(format!("{operation} failed with OSStatus {status}"))
}
