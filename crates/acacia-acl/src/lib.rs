//! Checked key-indexed ACL storage. Time mapping and interpolation belong to
//! the caller; the codec never resamples authored timestamps.

use std::{ffi::c_void, ptr::NonNull, sync::Arc};

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
mod wasm_shim;

#[cfg(not(target_endian = "little"))]
compile_error!("ACL key storage requires a little-endian target");

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("invalid or unsupported ACL scalar key payload")]
    InvalidData,
    #[error("ACL encoding needs finite values, 1..=4 components, and 1..=1048576 keys")]
    InvalidInput,
    #[error("ACL encoding failed")]
    EncodingFailed,
}

unsafe extern "C" {
    fn acacia_acl_create(bytes: *const u8, length: usize) -> *mut c_void;
    fn acacia_acl_destroy(handle: *mut c_void);
    fn acacia_acl_data(handle: *const c_void) -> *const u8;
    fn acacia_acl_size(handle: *const c_void) -> usize;
    fn acacia_acl_key(handle: *const c_void, index: u32, output: *mut f32) -> bool;
    #[cfg(feature = "authoring")]
    fn acacia_acl_encode(values: *const f32, count: u32, components: u32, precision: f32) -> *mut c_void;
}

#[derive(Debug)]
struct Decoder {
    handle: NonNull<c_void>,
    data: NonNull<u8>,
    byte_len: usize,
    count: usize,
    components: usize,
}

// SAFETY: Decoder owns immutable native storage. Sampling creates a separate
// stack-local context and writes only into the caller's output array. No native
// operation mutates the allocation after construction; Arc delays destruction
// until the final owner is dropped.
unsafe impl Send for Decoder {}
// SAFETY: The same immutability and per-call output/context invariants above
// permit concurrent reads. No mutable reference to native storage is exposed.
unsafe impl Sync for Decoder {}

impl Drop for Decoder {
    fn drop(&mut self) {
        // SAFETY: This is the unique native handle owner; each successful native
        // creation is paired with exactly one destroy after all Arc users drop.
        unsafe { acacia_acl_destroy(self.handle.as_ptr()) };
    }
}

#[derive(Clone, Debug)]
pub struct Keyframes(Arc<Decoder>);

impl Keyframes {
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, Error> {
        // SAFETY: The input slice is valid for length bytes during the call.
        // The native entry validates the full canonical layout before ACL can
        // inspect it, then copies into owned aligned storage. It never retains
        // a pointer into this Rust slice and catches C++ exceptions.
        let handle = unsafe { acacia_acl_create(bytes.as_ptr(), bytes.len()) };
        // SAFETY: create returns null or a new, completely validated handle.
        unsafe { Self::take_handle(handle) }.ok_or(Error::InvalidData)
    }

    /// Takes a fresh validated handle from create/encode, never arbitrary bytes.
    unsafe fn take_handle(handle: *mut c_void) -> Option<Self> {
        let handle = NonNull::new(handle)?;
        // SAFETY: The caller supplies a live validated handle. Its allocation
        // and reported length stay fixed until destroy, which this owner pairs.
        let byte_len = unsafe { acacia_acl_size(handle.as_ptr()) };
        // SAFETY: The validated handle owns this allocation for its full lifetime.
        let data = unsafe { acacia_acl_data(handle.as_ptr()) };
        let Some(data) = NonNull::new(data.cast_mut()) else {
            // SAFETY: No owner was constructed, so release this fresh handle.
            unsafe { acacia_acl_destroy(handle.as_ptr()) };
            return None;
        };
        // SAFETY: create verifies at least 71 initialized bytes and canonical
        // header offsets; native storage lives until the Decoder's Drop.
        let bytes = unsafe { std::slice::from_raw_parts(data.as_ptr(), byte_len) };
        let count = u32::from_le_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]) as usize;
        let components = usize::from(bytes[15]) + 1;
        Some(Self(Arc::new(Decoder {
            handle,
            data,
            byte_len,
            count,
            components,
        })))
    }

    pub fn len(&self) -> usize {
        self.0.count
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn components(&self) -> usize {
        self.0.components
    }

    pub fn as_bytes(&self) -> &[u8] {
        // SAFETY: This borrow keeps the Arc owner alive; bytes are immutable,
        // initialized, and precisely byte_len long. No mutable view is exposed.
        unsafe { std::slice::from_raw_parts(self.0.data.as_ptr(), self.0.byte_len) }
    }

    pub fn key(&self, index: usize) -> Option<[f32; 4]> {
        if index >= self.len() {
            return None;
        }
        let mut output = [0.0; 4];
        // SAFETY: A live validated handle and in-range index are supplied.
        // Native sampling writes at most four floats into this exclusive array.
        let success = unsafe { acacia_acl_key(self.0.handle.as_ptr(), index as u32, output.as_mut_ptr()) };
        success.then_some(output)
    }

    #[cfg(feature = "authoring")]
    pub fn encode(values: &[[f32; 4]], components: usize, precision: f32) -> Result<Self, Error> {
        if values.is_empty()
            || values.len() > 1_048_576
            || !(1..=4).contains(&components)
            || !precision.is_finite()
            || precision < 0.0
            || values.iter().flatten().any(|value| !value.is_finite())
        {
            return Err(Error::InvalidInput);
        }
        // SAFETY: Arrays are contiguous groups of four f32 values; count and
        // component bounds were checked. The encoder only reads this slice,
        // catches exceptions, and returns a new validated owned handle or null.
        let handle = unsafe {
            acacia_acl_encode(
                values.as_ptr().cast(),
                values.len() as u32,
                components as u32,
                precision,
            )
        };
        // SAFETY: encode uses the same validated constructor as from_bytes.
        unsafe { Self::take_handle(handle) }.ok_or(Error::EncodingFailed)
    }
}

impl serde::Serialize for Keyframes {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serde::Serialize::serialize(self.as_bytes(), serializer)
    }
}
impl<'de> serde::Deserialize<'de> for Keyframes {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let bytes = <Vec<u8> as serde::Deserialize>::deserialize(deserializer)?;
        Self::from_bytes(&bytes).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;
