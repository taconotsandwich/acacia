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

    /// Produce a *neutralized* copy of this slot for entity cloning.
    ///
    /// A `ScriptSlot`'s `gc_handle` refers to a single managed C# instance;
    /// copying it verbatim onto a clone would alias that instance across two
    /// entities, so despawning either would free the `GCHandle` out from under
    /// the other. The neutralized copy keeps the callback mask and enabled flag
    /// (so the scripting clone layer can reconstruct an equivalent script) but
    /// drops the managed handle (`gc_handle = 0`) and the started flag. A
    /// `gc_handle` of 0 is never a live instance, so dispatch and teardown skip
    /// such slots until the clone layer replaces this placeholder with a
    /// freshly-instantiated managed shell.
    #[inline]
    pub fn neutralized_clone(&self) -> Self {
        Self {
            gc_handle: 0,
            started: 0,
            ..*self
        }
    }

    /// Bare `clone_fn` for `ScriptSlot` archetype columns, registered with the
    /// ECS `ComponentRegistry` so that entity cloning neutralizes the handle
    /// instead of aliasing it (see [`neutralized_clone`](Self::neutralized_clone)).
    ///
    /// # Safety
    ///
    /// `src` must point to an initialized `ScriptSlot` and `dst` must be valid
    /// for a `ScriptSlot` write. `ScriptSlot` is `Copy` with no `Drop`, so no
    /// prior value at `dst` is dropped.
    pub unsafe fn clone_into_ptr(src: *const u8, dst: *mut u8) {
        let neutralized = unsafe { (*src.cast::<ScriptSlot>()).neutralized_clone() };
        unsafe { dst.cast::<ScriptSlot>().write(neutralized) };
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
    fn neutralized_clone_drops_handle_keeps_mask_and_enabled() {
        let mut slot = ScriptSlot::new(GCHandle(0xDEAD), 0x0001_0000_0007, CallbackMask(0x05));
        slot.started = 1;
        let neutral = slot.neutralized_clone();

        assert_eq!(neutral.gc_handle, 0, "managed handle must not be aliased");
        assert_eq!(neutral.started, 0, "clone has not started");
        assert_eq!(neutral.callback_mask, 0x05, "callback mask carries over");
        assert_eq!(neutral.entity_bits, slot.entity_bits, "entity bits copied");
        assert!(neutral.is_enabled(), "enabled state carries over");

        // Disabled source clones as disabled.
        slot.enabled = 0;
        assert!(!slot.neutralized_clone().is_enabled());
    }

    #[test]
    fn clone_into_ptr_neutralizes() {
        let src = ScriptSlot::new(GCHandle(0xBEEF), 0x99, CallbackMask(0x03));
        let mut dst = ScriptSlot::new(GCHandle(0x1111), 0x1, CallbackMask(0));
        unsafe {
            ScriptSlot::clone_into_ptr(
                &src as *const ScriptSlot as *const u8,
                &mut dst as *mut ScriptSlot as *mut u8,
            );
        }
        assert_eq!(dst.gc_handle, 0);
        assert_eq!(dst.callback_mask, 0x03);
        assert_eq!(dst.entity_bits, 0x99);
        assert!(dst.is_enabled());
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
