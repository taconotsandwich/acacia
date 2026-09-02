use std::ffi::{c_char, c_void};

pub type Boolean = u8;
pub type CFIndex = isize;
pub type CFTypeRef = *const c_void;
pub type CFStringRef = *const c_void;
pub type CFDictionaryRef = *const c_void;
pub type CFArrayRef = *const c_void;
pub type CFAllocatorRef = *const c_void;
pub type CMBlockBufferRef = *mut c_void;
pub type CMFormatDescriptionRef = *mut c_void;
pub type CMSampleBufferRef = *mut c_void;
pub type CVImageBufferRef = *mut c_void;
pub type VTDecompressionSessionRef = *mut c_void;
pub type OSStatus = i32;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct CMTime {
    pub value: i64,
    pub timescale: i32,
    pub flags: u32,
    pub epoch: i64,
}

#[repr(C)]
pub struct CMSampleTimingInfo {
    pub duration: CMTime,
    pub presentation_time_stamp: CMTime,
    pub decode_time_stamp: CMTime,
}

pub type OutputCallback =
    unsafe extern "C" fn(*mut c_void, *mut c_void, OSStatus, u32, CVImageBufferRef, CMTime, CMTime);

#[repr(C)]
pub struct VTDecompressionOutputCallbackRecord {
    pub callback: Option<OutputCallback>,
    pub refcon: *mut c_void,
}

pub type DictionaryRetainCallback =
    unsafe extern "C" fn(CFAllocatorRef, *const c_void) -> *const c_void;
pub type DictionaryReleaseCallback = unsafe extern "C" fn(CFAllocatorRef, *const c_void);
pub type DictionaryDescriptionCallback = unsafe extern "C" fn(*const c_void) -> CFStringRef;
pub type DictionaryEqualCallback = unsafe extern "C" fn(*const c_void, *const c_void) -> Boolean;
pub type DictionaryHashCallback = unsafe extern "C" fn(*const c_void) -> usize;

#[repr(C)]
pub struct CFDictionaryKeyCallBacks {
    pub version: CFIndex,
    pub retain: Option<DictionaryRetainCallback>,
    pub release: Option<DictionaryReleaseCallback>,
    pub copy_description: Option<DictionaryDescriptionCallback>,
    pub equal: Option<DictionaryEqualCallback>,
    pub hash: Option<DictionaryHashCallback>,
}

/// The CFArray callback vector.
///
/// Shares its four function slots with the dictionary value callbacks by
/// coincidence of layout, not by relation, so it is declared separately rather
/// than aliased -- the two vectors are free to diverge upstream.
#[repr(C)]
pub struct CFArrayCallBacks {
    pub version: CFIndex,
    pub retain: Option<DictionaryRetainCallback>,
    pub release: Option<DictionaryReleaseCallback>,
    pub copy_description: Option<DictionaryDescriptionCallback>,
    pub equal: Option<DictionaryEqualCallback>,
}

#[repr(C)]
pub struct CFDictionaryValueCallBacks {
    pub version: CFIndex,
    pub retain: Option<DictionaryRetainCallback>,
    pub release: Option<DictionaryReleaseCallback>,
    pub copy_description: Option<DictionaryDescriptionCallback>,
    pub equal: Option<DictionaryEqualCallback>,
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    #[link_name = "CFRelease"]
    pub fn cf_release(value: CFTypeRef);
    #[link_name = "CFStringCreateWithCString"]
    pub fn cf_string_create_with_c_string(
        allocator: CFAllocatorRef,
        string: *const c_char,
        encoding: u32,
    ) -> CFStringRef;
    #[link_name = "CFDataCreate"]
    pub fn cf_data_create(
        allocator: CFAllocatorRef,
        bytes: *const u8,
        length: CFIndex,
    ) -> CFTypeRef;
    #[link_name = "CFNumberCreate"]
    pub fn cf_number_create(
        allocator: CFAllocatorRef,
        number_type: CFIndex,
        value: *const c_void,
    ) -> CFTypeRef;
    #[link_name = "CFArrayCreate"]
    pub fn cf_array_create(
        allocator: CFAllocatorRef,
        values: *const *const c_void,
        count: CFIndex,
        callbacks: *const CFArrayCallBacks,
    ) -> CFArrayRef;
    #[link_name = "CFDictionaryCreate"]
    pub fn cf_dictionary_create(
        allocator: CFAllocatorRef,
        keys: *const *const c_void,
        values: *const *const c_void,
        count: CFIndex,
        key_callbacks: *const CFDictionaryKeyCallBacks,
        value_callbacks: *const CFDictionaryValueCallBacks,
    ) -> CFDictionaryRef;

    #[link_name = "kCFBooleanTrue"]
    pub static CF_BOOLEAN_TRUE: CFTypeRef;
    #[link_name = "kCFTypeArrayCallBacks"]
    pub static CF_TYPE_ARRAY_CALLBACKS: CFArrayCallBacks;
    #[link_name = "kCFTypeDictionaryKeyCallBacks"]
    pub static CF_TYPE_DICTIONARY_KEY_CALLBACKS: CFDictionaryKeyCallBacks;
    #[link_name = "kCFTypeDictionaryValueCallBacks"]
    pub static CF_TYPE_DICTIONARY_VALUE_CALLBACKS: CFDictionaryValueCallBacks;
}

#[link(name = "CoreMedia", kind = "framework")]
unsafe extern "C" {
    #[link_name = "CMVideoFormatDescriptionCreate"]
    pub fn cm_video_format_description_create(
        allocator: CFAllocatorRef,
        codec_type: u32,
        width: i32,
        height: i32,
        extensions: CFDictionaryRef,
        output: *mut CMFormatDescriptionRef,
    ) -> OSStatus;
    #[link_name = "CMBlockBufferCreateWithMemoryBlock"]
    pub fn cm_block_buffer_create_with_memory_block(
        structure_allocator: CFAllocatorRef,
        memory_block: *mut c_void,
        block_length: usize,
        block_allocator: CFAllocatorRef,
        custom_block_source: *const c_void,
        offset_to_data: usize,
        data_length: usize,
        flags: u32,
        output: *mut CMBlockBufferRef,
    ) -> OSStatus;
    #[link_name = "CMBlockBufferReplaceDataBytes"]
    pub fn cm_block_buffer_replace_data_bytes(
        source: *const c_void,
        destination: CMBlockBufferRef,
        offset_into_destination: usize,
        data_length: usize,
    ) -> OSStatus;
    #[link_name = "CMSampleBufferCreateReady"]
    pub fn cm_sample_buffer_create_ready(
        allocator: CFAllocatorRef,
        data_buffer: CMBlockBufferRef,
        format_description: CMFormatDescriptionRef,
        sample_count: CFIndex,
        timing_count: CFIndex,
        timing: *const CMSampleTimingInfo,
        size_count: CFIndex,
        sizes: *const usize,
        output: *mut CMSampleBufferRef,
    ) -> OSStatus;

    #[link_name = "kCMFormatDescriptionExtension_SampleDescriptionExtensionAtoms"]
    pub static CM_EXTENSION_SAMPLE_DESCRIPTION_ATOMS: CFStringRef;
}

#[link(name = "CoreVideo", kind = "framework")]
unsafe extern "C" {
    #[link_name = "CVPixelBufferLockBaseAddress"]
    pub fn cv_pixel_buffer_lock_base_address(buffer: CVImageBufferRef, flags: u64) -> i32;
    #[link_name = "CVPixelBufferUnlockBaseAddress"]
    pub fn cv_pixel_buffer_unlock_base_address(buffer: CVImageBufferRef, flags: u64) -> i32;
    #[link_name = "CVPixelBufferGetWidth"]
    pub fn cv_pixel_buffer_get_width(buffer: CVImageBufferRef) -> usize;
    #[link_name = "CVPixelBufferGetHeight"]
    pub fn cv_pixel_buffer_get_height(buffer: CVImageBufferRef) -> usize;
    #[link_name = "CVPixelBufferGetPixelFormatType"]
    pub fn cv_pixel_buffer_get_pixel_format_type(buffer: CVImageBufferRef) -> u32;
    #[link_name = "CVPixelBufferGetPlaneCount"]
    pub fn cv_pixel_buffer_get_plane_count(buffer: CVImageBufferRef) -> usize;
    #[link_name = "CVPixelBufferGetWidthOfPlane"]
    pub fn cv_pixel_buffer_get_width_of_plane(buffer: CVImageBufferRef, plane: usize) -> usize;
    #[link_name = "CVPixelBufferGetHeightOfPlane"]
    pub fn cv_pixel_buffer_get_height_of_plane(buffer: CVImageBufferRef, plane: usize) -> usize;
    #[link_name = "CVPixelBufferGetBaseAddressOfPlane"]
    pub fn cv_pixel_buffer_get_base_address_of_plane(
        buffer: CVImageBufferRef,
        plane: usize,
    ) -> *const u8;
    #[link_name = "CVPixelBufferGetBytesPerRowOfPlane"]
    pub fn cv_pixel_buffer_get_bytes_per_row_of_plane(
        buffer: CVImageBufferRef,
        plane: usize,
    ) -> usize;
    #[link_name = "CVBufferGetAttachment"]
    pub fn cv_buffer_get_attachment(
        buffer: CVImageBufferRef,
        key: CFStringRef,
        attachment_mode: *mut u32,
    ) -> CFTypeRef;
    #[link_name = "CVYCbCrMatrixGetIntegerCodePointForString"]
    pub fn cv_ycbcr_matrix_code_point(value: CFStringRef) -> i32;
    #[link_name = "CVColorPrimariesGetIntegerCodePointForString"]
    pub fn cv_color_primaries_code_point(value: CFStringRef) -> i32;
    #[link_name = "CVTransferFunctionGetIntegerCodePointForString"]
    pub fn cv_transfer_function_code_point(value: CFStringRef) -> i32;

    #[link_name = "kCVPixelBufferPixelFormatTypeKey"]
    pub static CV_PIXEL_BUFFER_PIXEL_FORMAT_TYPE_KEY: CFStringRef;
    #[link_name = "kCVPixelBufferIOSurfacePropertiesKey"]
    pub static CV_PIXEL_BUFFER_IO_SURFACE_PROPERTIES_KEY: CFStringRef;
    #[link_name = "kCVImageBufferYCbCrMatrixKey"]
    pub static CV_IMAGE_BUFFER_YCBCR_MATRIX_KEY: CFStringRef;
    #[link_name = "kCVImageBufferColorPrimariesKey"]
    pub static CV_IMAGE_BUFFER_COLOR_PRIMARIES_KEY: CFStringRef;
    #[link_name = "kCVImageBufferTransferFunctionKey"]
    pub static CV_IMAGE_BUFFER_TRANSFER_FUNCTION_KEY: CFStringRef;
}

#[link(name = "VideoToolbox", kind = "framework")]
unsafe extern "C" {
    #[link_name = "VTIsHardwareDecodeSupported"]
    pub fn vt_is_hardware_decode_supported(codec_type: u32) -> Boolean;
    #[link_name = "VTDecompressionSessionCreate"]
    pub fn vt_decompression_session_create(
        allocator: CFAllocatorRef,
        format_description: CMFormatDescriptionRef,
        decoder_specification: CFDictionaryRef,
        image_buffer_attributes: CFDictionaryRef,
        callback: *const VTDecompressionOutputCallbackRecord,
        output: *mut VTDecompressionSessionRef,
    ) -> OSStatus;
    #[link_name = "VTDecompressionSessionDecodeFrame"]
    pub fn vt_decompression_session_decode_frame(
        session: VTDecompressionSessionRef,
        sample_buffer: CMSampleBufferRef,
        decode_flags: u32,
        source_frame_refcon: *mut c_void,
        info_flags: *mut u32,
    ) -> OSStatus;
    #[link_name = "VTDecompressionSessionWaitForAsynchronousFrames"]
    pub fn vt_decompression_session_wait_for_asynchronous_frames(
        session: VTDecompressionSessionRef,
    ) -> OSStatus;
    #[link_name = "VTDecompressionSessionInvalidate"]
    pub fn vt_decompression_session_invalidate(session: VTDecompressionSessionRef);
}
