use std::mem::MaybeUninit;
use std::ptr::NonNull;

use rav1d::include::dav1d::{
    data::Dav1dData,
    dav1d::{Dav1dContext, Dav1dSettings},
    headers::Dav1dSequenceHeader,
    picture::Dav1dPicture,
};
use rav1d::src::lib::{
    dav1d_close, dav1d_data_create, dav1d_data_unref, dav1d_default_settings, dav1d_flush,
    dav1d_get_picture, dav1d_open, dav1d_picture_unref, dav1d_send_data,
};

// These entry points belong to this Rust decoder. ELF consumers such as
// libavcodec must resolve their dav1d calls through their own libdav1d ABI.
// The assembly also addresses private Rust tables directly; they must
// resolve locally when this decoder is linked into a shared library. Kani
// cannot compile global assembly, and symbol visibility does not affect its
// proofs, so its builds leave the directive out.
#[cfg(all(target_os = "linux", not(kani)))]
core::arch::global_asm!(
    ".hidden dav1d_version, dav1d_version_api, dav1d_default_settings",
    ".hidden dav1d_get_frame_delay, dav1d_open, dav1d_parse_sequence_header",
    ".hidden dav1d_send_data, dav1d_get_picture, dav1d_apply_grain",
    ".hidden dav1d_flush, dav1d_close, dav1d_get_event_flags",
    ".hidden dav1d_get_decode_error_data_props, dav1d_picture_unref",
    ".hidden dav1d_data_create, dav1d_data_wrap, dav1d_data_wrap_user_data",
    ".hidden dav1d_data_unref, dav1d_data_props_unref, dav1d_set_cpu_flags_mask",
    ".hidden dav1d_dr_intra_derivative, dav1d_filter_intra_taps, dav1d_gaussian_sequence",
    ".hidden dav1d_mc_subpel_filters, dav1d_mc_warp_filter, dav1d_resize_filter",
    ".hidden dav1d_sgr_x_by_x",
);

pub(super) struct NativeDecoder {
    context: Option<Dav1dContext>,
    pending: Dav1dData,
}

// SAFETY: The context supports moving between threads. All operations require
// exclusive access, and the pending packet owns its allocation.
unsafe impl Send for NativeDecoder {}

impl NativeDecoder {
    pub(super) fn open(
        threads: u32,
        frame_size_limit: u32,
        apply_grain: bool,
    ) -> Result<Self, i32> {
        let mut settings = MaybeUninit::<Dav1dSettings>::uninit();
        // SAFETY: The function initializes the entire settings struct.
        unsafe { dav1d_default_settings(NonNull::from(&mut settings).cast()) };
        // SAFETY: Initialized by dav1d_default_settings above.
        let mut settings = unsafe { settings.assume_init() };
        settings.n_threads = threads as i32;
        settings.apply_grain = i32::from(apply_grain);
        settings.frame_size_limit = frame_size_limit;
        let mut context = None;
        // SAFETY: Both pointers are valid for the duration of the call.
        let result = unsafe {
            dav1d_open(
                Some(NonNull::from(&mut context)),
                Some(NonNull::from(&mut settings)),
            )
        };
        if result.0 < 0 {
            return Err(result.0);
        }
        Ok(Self {
            context,
            pending: Dav1dData::default(),
        })
    }

    pub(super) fn send(
        &mut self,
        bytes: &[u8],
        timestamp: Option<i64>,
        duration: Option<i64>,
    ) -> Result<(), i32> {
        assert_eq!(
            self.pending.sz, 0,
            "pending AV1 packet must be consumed first"
        );
        self.clear_pending();
        // SAFETY: The writable struct is retained until the allocation is released.
        let allocation =
            unsafe { dav1d_data_create(Some(NonNull::from(&mut self.pending)), bytes.len()) };
        let Some(allocation) = NonNull::new(allocation) else {
            return Err(-libc::ENOMEM);
        };
        // SAFETY: dav1d_data_create allocated bytes.len() writable bytes, and
        // the input slice cannot overlap that new allocation.
        unsafe {
            allocation
                .as_ptr()
                .copy_from_nonoverlapping(bytes.as_ptr(), bytes.len())
        };
        self.pending.m.timestamp = timestamp.unwrap_or(i64::MIN);
        self.pending.m.duration = duration.unwrap_or(0);
        self.retry()
    }

    pub(super) fn retry(&mut self) -> Result<(), i32> {
        // SAFETY: The context is open and pending owns its initialized packet.
        let result =
            unsafe { dav1d_send_data(self.context, Some(NonNull::from(&mut self.pending))) };
        if result.0 < 0 {
            if result.0 != -libc::EAGAIN {
                self.clear_pending();
            }
            return Err(result.0);
        }
        if self.pending.sz > 0 {
            return Err(-libc::EAGAIN);
        }
        self.clear_pending();
        Ok(())
    }

    pub(super) fn picture(&mut self) -> Result<NativePicture, i32> {
        let mut picture = NativePicture(Dav1dPicture::default());
        // SAFETY: The context is open and the output struct is writable.
        let result =
            unsafe { dav1d_get_picture(self.context, Some(NonNull::from(&mut picture.0))) };
        if result.0 < 0 {
            // The released API also returns owned metadata on a failed output.
            // NativePicture releases it on this error path as well as on success.
            return Err(result.0);
        }
        Ok(picture)
    }

    pub(super) fn flush(&mut self) {
        // SAFETY: The context was opened successfully and has not been closed.
        unsafe { dav1d_flush(self.context.expect("open decoder")) };
        self.clear_pending();
    }

    fn clear_pending(&mut self) {
        // SAFETY: pending is initialized and exclusively owned by this decoder.
        unsafe { dav1d_data_unref(Some(NonNull::from(&mut self.pending))) };
    }
}

impl Drop for NativeDecoder {
    fn drop(&mut self) {
        self.clear_pending();
        // SAFETY: This is the sole owner and closes the context exactly once.
        unsafe { dav1d_close(Some(NonNull::from(&mut self.context))) };
    }
}

pub(super) struct NativePicture(pub(super) Dav1dPicture);

impl NativePicture {
    pub(super) fn header(&self) -> &Dav1dSequenceHeader {
        // SAFETY: Successful decoded pictures retain their sequence header
        // until NativePicture is dropped. No mutable access is exposed.
        unsafe {
            self.0
                .seq_hdr
                .expect("decoded AV1 sequence header")
                .as_ref()
        }
    }

    pub(super) fn plane(&self, component: usize, rows: usize) -> &[u8] {
        let stride = self.0.stride[usize::from(component != 0)];
        let length = usize::try_from(stride).expect("default decoder uses positive strides") * rows;
        let data = self.0.data[component].expect("decoded AV1 plane");
        // SAFETY: The default allocator supplies stride * rows initialized
        // bytes. Callers request only visible rows after validating 8-bit I420.
        // The picture retains the allocation for the lifetime of this slice.
        unsafe { std::slice::from_raw_parts(data.as_ptr().cast(), length) }
    }
}

impl Drop for NativePicture {
    fn drop(&mut self) {
        // SAFETY: This picture owns the references returned by get_picture.
        unsafe { dav1d_picture_unref(Some(NonNull::from(&mut self.0))) };
        // The 1.1.0 C unref API writes back an owned empty ITU-T metadata Arc.
        // Release that final reference instead of discarding the raw handle.
        if let Some(metadata) = self.0.itut_t35_ref.take() {
            // SAFETY: unref produced this owned handle through RawArc::from_arc.
            drop(unsafe { metadata.into_arc() });
        }
    }
}
