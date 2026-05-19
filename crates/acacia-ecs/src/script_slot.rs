use crate::script_host::{CallbackMask, GCHandle};

/// Fixed-size data stored in an ECS archetype column for each script instance.
///
/// Each script TYPE gets its own `ComponentTypeId`, so the archetype column
/// holds `ScriptSlot` values for that specific script type. `ScriptSlot` is
/// `#[repr(C)]` and `Copy` so it can live in a `BlobVec`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ScriptSlot {
    /// GCHandle to the .NET managed object.
    pub gc_handle: u64,
    /// Encoded entity handle (generation << 32 | index) for lifecycle dispatch.
    pub entity_bits: u64,
    /// Bitmask of which lifecycle callbacks this script type implements.
    pub callback_mask: u8,
    /// Whether this script instance is enabled.
    pub enabled: u8,
    /// Whether OnStart has been called for this instance.
    pub started: u8,
    /// Padding to ensure 24-byte total size with natural alignment.
    pub _pad: [u8; 5],
}

impl ScriptSlot {
    /// Create a new `ScriptSlot` for the given managed object and entity.
    pub fn new(gc_handle: GCHandle, entity_bits: u64, callback_mask: CallbackMask) -> Self {
        Self {
            gc_handle: gc_handle.0,
            entity_bits,
            callback_mask: callback_mask.0,
            enabled: 1,
            started: 0,
            _pad: [0; 5],
        }
    }

    /// Returns true if the script instance is enabled.
    #[inline]
    pub fn is_enabled(&self) -> bool {
        self.enabled != 0
    }

    /// Returns true if OnStart has been called.
    #[inline]
    pub fn is_started(&self) -> bool {
        self.started != 0
    }

    /// Returns the callback mask.
    #[inline]
    pub fn mask(&self) -> CallbackMask {
        CallbackMask(self.callback_mask)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem;

    #[test]
    fn script_slot_is_24_bytes() {
        assert_eq!(mem::size_of::<ScriptSlot>(), 24);
    }

    #[test]
    fn script_slot_alignment_is_8() {
        assert_eq!(mem::align_of::<ScriptSlot>(), 8);
    }

    #[test]
    fn script_slot_new_defaults() {
        let slot = ScriptSlot::new(GCHandle(42), 0x0001_0000_0005, CallbackMask(0x03));
        assert_eq!(slot.gc_handle, 42);
        assert_eq!(slot.entity_bits, 0x0001_0000_0005);
        assert_eq!(slot.callback_mask, 0x03);
        assert!(slot.is_enabled());
        assert!(!slot.is_started());
    }

    #[test]
    fn script_slot_is_copy() {
        let a = ScriptSlot::new(GCHandle(1), 0, CallbackMask(0));
        let b = a;
        assert_eq!(a.gc_handle, b.gc_handle);
    }

    #[test]
    fn script_slot_mask_accessor() {
        let slot = ScriptSlot::new(
            GCHandle(1),
            0,
            CallbackMask(CallbackMask::CB_UPDATE | CallbackMask::CB_LATE),
        );
        assert!(slot.mask().has(CallbackMask::CB_UPDATE));
        assert!(slot.mask().has(CallbackMask::CB_LATE));
        assert!(!slot.mask().has(CallbackMask::CB_START));
    }
}
