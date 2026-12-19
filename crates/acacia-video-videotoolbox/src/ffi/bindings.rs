use std::ffi::c_void;

use objc2_core_foundation::CFString;

pub type Boolean = u8;
pub type CFIndex = isize;
pub type CFTypeRef = *const c_void;
pub type CFStringRef = *const c_void;
pub type CFDictionaryRef = *const c_void;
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
    pub static CM_EXTENSION_SAMPLE_DESCRIPTION_ATOMS: &'static CFString;
}

#[cfg(target_os = "macos")]
#[link(name = "IOSurface", kind = "framework")]
unsafe extern "C" {
    #[link_name = "IOSurfaceCreateMachPort"]
    pub fn io_surface_create_mach_port(surface: *mut c_void) -> u32;
}

#[link(name = "CoreVideo", kind = "framework")]
unsafe extern "C" {
    #[cfg(target_os = "macos")]
    #[link_name = "CVPixelBufferGetIOSurface"]
    pub fn cv_pixel_buffer_get_io_surface(buffer: CVImageBufferRef) -> *mut c_void;
    #[link_name = "kCVPixelBufferMetalCompatibilityKey"]
    pub static CV_PIXEL_BUFFER_METAL_COMPATIBILITY_KEY: &'static CFString;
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
    pub fn cv_pixel_buffer_get_base_address_of_plane(buffer: CVImageBufferRef, plane: usize) -> *const u8;
    #[link_name = "CVPixelBufferGetBytesPerRowOfPlane"]
    pub fn cv_pixel_buffer_get_bytes_per_row_of_plane(buffer: CVImageBufferRef, plane: usize) -> usize;
    #[link_name = "CVBufferGetAttachment"]
    pub fn cv_buffer_get_attachment(buffer: CVImageBufferRef, key: CFStringRef, attachment_mode: *mut u32)
    -> CFTypeRef;
    #[link_name = "CVYCbCrMatrixGetIntegerCodePointForString"]
    pub fn cv_ycbcr_matrix_code_point(value: CFStringRef) -> i32;
    #[link_name = "CVColorPrimariesGetIntegerCodePointForString"]
    pub fn cv_color_primaries_code_point(value: CFStringRef) -> i32;
    #[link_name = "CVTransferFunctionGetIntegerCodePointForString"]
    pub fn cv_transfer_function_code_point(value: CFStringRef) -> i32;

    #[link_name = "kCVPixelBufferPixelFormatTypeKey"]
    pub static CV_PIXEL_BUFFER_PIXEL_FORMAT_TYPE_KEY: &'static CFString;
    #[link_name = "kCVPixelBufferIOSurfacePropertiesKey"]
    pub static CV_PIXEL_BUFFER_IO_SURFACE_PROPERTIES_KEY: &'static CFString;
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
    pub fn vt_decompression_session_wait_for_asynchronous_frames(session: VTDecompressionSessionRef) -> OSStatus;
    #[link_name = "VTDecompressionSessionInvalidate"]
    pub fn vt_decompression_session_invalidate(session: VTDecompressionSessionRef);
}
