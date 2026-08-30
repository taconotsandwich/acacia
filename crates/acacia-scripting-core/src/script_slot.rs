use crate::script_host::{CallbackMask, GCHandle};

/// Fixed-size managed handle and lifecycle state for one script instance.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ScriptSlot {
    /// GCHandle to the .NET managed object.
    pub gc_handle: u64,
    /// Encoded entity handle (generation << 32 | index) for lifecycle dispatch.
    pub entity_bits: u64,
    /// Bitmask of which lifecycle callbacks this script type implements.
    pub callback_mask: u16,
    /// Whether this script instance is enabled.
    pub enabled: u8,
    /// Whether OnStart has been called for this instance.
    pub started: u8,
    /// Padding to ensure 24-byte total size with natural alignment.
    pub _pad: [u8; 4],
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
            _pad: [0; 4],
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
}

#[cfg(test)]
#[path = "tests/script_slot/mod.rs"]
mod tests;
