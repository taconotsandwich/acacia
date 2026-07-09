/// Opaque type identifier for a C# script class. In the full engine this would
/// be assigned by the scripting runtime; here it is just a numeric id.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ScriptTypeId(pub u64);

/// Opaque handle to a managed object on the C# GC heap.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct GCHandle(pub u64);

/// Bitmask indicating which lifecycle callbacks a script type overrides.
/// Used to skip FFI dispatch for callbacks the script doesn't implement.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CallbackMask(pub u8);

impl CallbackMask {
    pub const CB_AWAKE: u8 = 1 << 0;
    pub const CB_START: u8 = 1 << 1;
    pub const CB_UPDATE: u8 = 1 << 2;
    pub const CB_FIXED: u8 = 1 << 3;
    pub const CB_LATE: u8 = 1 << 4;
    pub const CB_ON_ENABLE: u8 = 1 << 5;
    pub const CB_ON_DISABLE: u8 = 1 << 6;
    pub const CB_DESTROY: u8 = 1 << 7;

    pub const ALL: Self = Self(
        Self::CB_START
            | Self::CB_UPDATE
            | Self::CB_FIXED
            | Self::CB_LATE
            | Self::CB_DESTROY
            | Self::CB_AWAKE
            | Self::CB_ON_ENABLE
            | Self::CB_ON_DISABLE,
    );

    pub const NONE: Self = Self(0);

    /// Returns true if the given bit is set in this mask.
    pub fn has(self, bit: u8) -> bool {
        self.0 & bit != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn callback_mask_has_checks_bits() {
        let mask = CallbackMask(CallbackMask::CB_START | CallbackMask::CB_UPDATE);
        assert!(mask.has(CallbackMask::CB_START));
        assert!(mask.has(CallbackMask::CB_UPDATE));
        assert!(!mask.has(CallbackMask::CB_FIXED));
        assert!(!mask.has(CallbackMask::CB_LATE));
        assert!(!mask.has(CallbackMask::CB_DESTROY));
    }

    #[test]
    fn callback_mask_all_has_every_bit() {
        let mask = CallbackMask::ALL;
        assert!(mask.has(CallbackMask::CB_START));
        assert!(mask.has(CallbackMask::CB_UPDATE));
        assert!(mask.has(CallbackMask::CB_FIXED));
        assert!(mask.has(CallbackMask::CB_LATE));
        assert!(mask.has(CallbackMask::CB_DESTROY));
        assert!(mask.has(CallbackMask::CB_AWAKE));
        assert!(mask.has(CallbackMask::CB_ON_ENABLE));
        assert!(mask.has(CallbackMask::CB_ON_DISABLE));
    }

    #[test]
    fn callback_mask_none_has_no_bits() {
        let mask = CallbackMask::NONE;
        assert!(!mask.has(CallbackMask::CB_START));
        assert!(!mask.has(CallbackMask::CB_UPDATE));
        assert!(!mask.has(CallbackMask::CB_FIXED));
        assert!(!mask.has(CallbackMask::CB_LATE));
        assert!(!mask.has(CallbackMask::CB_DESTROY));
        assert!(!mask.has(CallbackMask::CB_AWAKE));
        assert!(!mask.has(CallbackMask::CB_ON_ENABLE));
        assert!(!mask.has(CallbackMask::CB_ON_DISABLE));
    }
}
