mod bindings;
mod pixel;

use std::collections::VecDeque;
use std::ffi::c_void;
use std::ptr::{self, NonNull};
use std::sync::{Mutex, MutexGuard};

use acacia_video::VideoError;

use self::bindings as b;

pub(crate) use self::pixel::RawFrame;

const AV1_CODEC_TYPE: u32 = u32::from_be_bytes(*b"av01");
const NV12_VIDEO_RANGE: i32 = i32::from_be_bytes(*b"420v");
const NV12_FULL_RANGE: i32 = i32::from_be_bytes(*b"420f");
const CF_NUMBER_SINT32_TYPE: b::CFIndex = 3;
const CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
const CM_BLOCK_BUFFER_ASSURE_MEMORY_NOW: u32 = 1;
const CM_TIME_VALID: u32 = 1;
const CM_TIME_SCALE: i32 = 1_000_000;

pub(crate) fn is_av1_hardware_decode_supported() -> bool {
    // SAFETY: This process is linked to VideoToolbox, and the fourcc is the
    // public kCMVideoCodecType_AV1 value accepted by this side-effect-free probe.
    unsafe { b::vt_is_hardware_decode_supported(AV1_CODEC_TYPE) != 0 }
}

pub(crate) struct Session {
    raw: NonNull<c_void>,
    format: OwnedCf,
    output: Box<OutputState>,
}

// SAFETY: A Session is owned and called by one decoder thread at a time. The
// only native callback state that can be reached from another thread is behind
// OutputState's Mutex, and Drop invalidates the native session before freeing it.
unsafe impl Send for Session {}

impl Session {
    pub(crate) fn new(width: u32, height: u32, configuration: &[u8]) -> Result<Self, VideoError> {
        let format = format_description(width, height, configuration)?;
        let decoder_specification = hardware_decoder_specification()?;
        let image_attributes = image_buffer_attributes()?;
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
                format.raw_mut(),
                decoder_specification.raw(),
                image_attributes.raw(),
                &callback,
                &mut raw,
            )
        };
        check_status(status, "create VideoToolbox AV1 decompression session")?;
        let raw = NonNull::new(raw).ok_or_else(|| {
            VideoError::Decode(
                "create VideoToolbox AV1 decompression session returned no session".into(),
            )
        })?;

        // VideoToolbox retains what it needs from both dictionaries before the
        // create call returns. Their Create Rule references are released here;
        // the format stays owned because each sample buffer also refers to it.
        Ok(Self {
            raw,
            format,
            output,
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
                self.raw.as_ptr(),
                sample.raw_mut(),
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
        let status =
            unsafe { b::vt_decompression_session_wait_for_asynchronous_frames(self.raw.as_ptr()) };
        check_status(status, "finish delayed VideoToolbox AV1 frames")?;
        Ok(self.take_outputs())
    }

    pub(crate) fn flush(&mut self) -> Result<(), VideoError> {
        // SAFETY: The live session is exclusively owned here. VideoToolbox's
        // wait operation first finishes the delayed-picture buffer, then waits
        // for every asynchronous callback. Clearing only after it returns
        // discards both delayed and in-flight pre-seek output, so none can
        // arrive after the queue is cleared.
        let status =
            unsafe { b::vt_decompression_session_wait_for_asynchronous_frames(self.raw.as_ptr()) };
        self.locked_outputs().clear();
        check_status(status, "flush VideoToolbox AV1 decompression session")
    }

    fn sample_buffer(
        &self,
        bytes: &[u8],
        pts: Option<f64>,
        duration: Option<f64>,
    ) -> Result<OwnedCf, VideoError> {
        if bytes.is_empty() {
            return Err(VideoError::Decode(
                "VideoToolbox received an empty AV1 packet".into(),
            ));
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
        let block = OwnedCf::from_create(block, "allocate CoreMedia AV1 block buffer")?;

        // SAFETY: CoreMedia allocated a writable block of exactly bytes.len()
        // bytes, and the source slice remains live for the duration of the copy.
        let status = unsafe {
            b::cm_block_buffer_replace_data_bytes(
                bytes.as_ptr().cast(),
                block.raw_mut(),
                0,
                bytes.len(),
            )
        };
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
                block.raw_mut(),
                self.format.raw_mut(),
                1,
                1,
                &timing,
                1,
                &sample_size,
                &mut sample,
            )
        };
        check_status(status, "create CoreMedia AV1 sample buffer")?;
        OwnedCf::from_create(sample, "create CoreMedia AV1 sample buffer")
    }

    fn take_outputs(&self) -> Vec<Result<RawFrame, VideoError>> {
        self.locked_outputs().drain(..).collect()
    }

    fn locked_outputs(&self) -> MutexGuard<'_, VecDeque<Result<RawFrame, VideoError>>> {
        self.output
            .frames
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: `raw` is this Session's live Create Rule reference. Invalidate
        // ends every callback before CFRelease balances that reference; only
        // then may Rust drop the callback state and retained format description.
        unsafe {
            b::vt_decompression_session_invalidate(self.raw.as_ptr());
            b::cf_release(self.raw.as_ptr());
        }
    }
}

#[derive(Default)]
struct OutputState {
    frames: Mutex<VecDeque<Result<RawFrame, VideoError>>>,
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
        pixel::copy_pixel_buffer(
            image_buffer,
            cm_time_seconds(pts),
            cm_time_seconds(duration),
        )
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

fn format_description(
    width: u32,
    height: u32,
    configuration: &[u8],
) -> Result<OwnedCf, VideoError> {
    let data_length = b::CFIndex::try_from(configuration.len())
        .map_err(|_| VideoError::Decode("AV1 configuration record is too large".into()))?;
    // SAFETY: The configuration slice is live for the copy, and CFDataCreate
    // returns a Create Rule reference independently owning those bytes.
    let data = unsafe { b::cf_data_create(ptr::null(), configuration.as_ptr(), data_length) };
    let data = OwnedCf::from_create(data.cast_mut(), "create AV1 configuration data")?;

    // SAFETY: The static NUL-terminated bytes are valid UTF-8 for the atom name,
    // and CFStringCreateWithCString returns a Create Rule reference.
    let atom_name = unsafe {
        b::cf_string_create_with_c_string(ptr::null(), c"av1C".as_ptr(), CF_STRING_ENCODING_UTF8)
    };
    let atom_name = OwnedCf::from_create(atom_name.cast_mut(), "create av1C atom name")?;
    let atoms = dictionary(&[(atom_name.raw(), data.raw())])?;
    // SAFETY: CoreMedia exports this immutable key for the process lifetime.
    let extension_key = unsafe { b::CM_EXTENSION_SAMPLE_DESCRIPTION_ATOMS };
    let extensions = dictionary(&[(extension_key, atoms.raw())])?;

    let width = i32::try_from(width).map_err(|_| {
        VideoError::Unsupported("AV1 coded width exceeds VideoToolbox limits".into())
    })?;
    let height = i32::try_from(height).map_err(|_| {
        VideoError::Unsupported("AV1 coded height exceeds VideoToolbox limits".into())
    })?;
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
            extensions.raw(),
            &mut format,
        )
    };
    check_status(status, "create AV1 CoreMedia format description")?;
    OwnedCf::from_create(format, "create AV1 CoreMedia format description")
}

fn hardware_decoder_specification() -> Result<OwnedCf, VideoError> {
    // The exported key is unavailable before iOS and tvOS 17, while the
    // documented CFString value works through the dictionary's value equality
    // without creating a launch-time dependency on that newer global.
    // SAFETY: The static NUL-terminated bytes are valid UTF-8, and
    // CFStringCreateWithCString returns a Create Rule reference.
    let key = unsafe {
        b::cf_string_create_with_c_string(
            ptr::null(),
            c"RequireHardwareAcceleratedVideoDecoder".as_ptr(),
            CF_STRING_ENCODING_UTF8,
        )
    };
    let key = OwnedCf::from_create(key.cast_mut(), "create hardware decoder requirement key")?;
    // SAFETY: Core Foundation exports this immutable boolean for the process
    // lifetime, and the dictionary retains both key and value.
    let value = unsafe { b::CF_BOOLEAN_TRUE };
    dictionary(&[(key.raw(), value)])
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
fn image_buffer_attributes() -> Result<OwnedCf, VideoError> {
    let video_range = pixel_format_number(NV12_VIDEO_RANGE, "420v")?;
    let full_range = pixel_format_number(NV12_FULL_RANGE, "420f")?;
    let formats = array(&[video_range.raw(), full_range.raw()])?;
    let io_surface_properties = dictionary(&[])?;
    // SAFETY: CoreVideo exports both immutable keys for the process lifetime.
    let (format_key, io_surface_key) = unsafe {
        (
            b::CV_PIXEL_BUFFER_PIXEL_FORMAT_TYPE_KEY,
            b::CV_PIXEL_BUFFER_IO_SURFACE_PROPERTIES_KEY,
        )
    };
    dictionary(&[
        (format_key, formats.raw()),
        (io_surface_key, io_surface_properties.raw()),
    ])
}

fn pixel_format_number(format: i32, name: &str) -> Result<OwnedCf, VideoError> {
    // SAFETY: CFNumberCreate copies the pointed-to i32 and returns a Create Rule
    // reference whose numeric type matches kCFNumberSInt32Type.
    let number = unsafe {
        b::cf_number_create(
            ptr::null(),
            CF_NUMBER_SINT32_TYPE,
            (&format as *const i32).cast(),
        )
    };
    OwnedCf::from_create(
        number.cast_mut(),
        &format!("create {name} pixel format number"),
    )
}

fn array(values: &[b::CFTypeRef]) -> Result<OwnedCf, VideoError> {
    let count = b::CFIndex::try_from(values.len())
        .map_err(|_| VideoError::Decode("Core Foundation array is too large".into()))?;
    // SAFETY: Every element names a live CF object, the slice covers `count`
    // entries, and the standard CFType callbacks retain each one for the Create
    // Rule array returned here.
    let array = unsafe {
        b::cf_array_create(
            ptr::null(),
            values.as_ptr(),
            count,
            ptr::addr_of!(b::CF_TYPE_ARRAY_CALLBACKS),
        )
    };
    OwnedCf::from_create(array.cast_mut(), "create Core Foundation array")
}

fn dictionary(entries: &[(b::CFTypeRef, b::CFTypeRef)]) -> Result<OwnedCf, VideoError> {
    let count = b::CFIndex::try_from(entries.len())
        .map_err(|_| VideoError::Decode("Core Foundation dictionary is too large".into()))?;
    let keys: Vec<_> = entries.iter().map(|(key, _)| *key).collect();
    let values: Vec<_> = entries.iter().map(|(_, value)| *value).collect();
    let keys = if keys.is_empty() {
        ptr::null()
    } else {
        keys.as_ptr()
    };
    let values = if values.is_empty() {
        ptr::null()
    } else {
        values.as_ptr()
    };
    // SAFETY: All entry pointers name live CF objects, the arrays cover `count`
    // entries, and the standard CFType callbacks retain every key and value for
    // the Create Rule dictionary returned here.
    let dictionary = unsafe {
        b::cf_dictionary_create(
            ptr::null(),
            keys,
            values,
            count,
            ptr::addr_of!(b::CF_TYPE_DICTIONARY_KEY_CALLBACKS),
            ptr::addr_of!(b::CF_TYPE_DICTIONARY_VALUE_CALLBACKS),
        )
    };
    OwnedCf::from_create(dictionary.cast_mut(), "create Core Foundation dictionary")
}

struct OwnedCf(NonNull<c_void>);

impl OwnedCf {
    fn from_create(raw: *mut c_void, operation: &str) -> Result<Self, VideoError> {
        NonNull::new(raw)
            .map(Self)
            .ok_or_else(|| VideoError::Decode(format!("{operation} returned no object")))
    }

    fn raw(&self) -> b::CFTypeRef {
        self.0.as_ptr()
    }

    fn raw_mut(&self) -> *mut c_void {
        self.0.as_ptr()
    }
}

impl Drop for OwnedCf {
    fn drop(&mut self) {
        // SAFETY: OwnedCf is created only from functions with Create Rule
        // ownership, and this single release balances that reference.
        unsafe { b::cf_release(self.0.as_ptr()) }
    }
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
