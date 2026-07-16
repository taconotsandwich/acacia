//! Mapping the eight callback traits onto the engine's callback mask bits.
//!
//! Rust scripts share the engine's [`acacia_scripting_core::CallbackMask`]
//! representation with C#: one `u8`, one bit per lifecycle callback. This
//! module names each callback ([`Callback`]) and maps it to the *exact*
//! `CallbackMask::CB_*` bit, plus a helper to [`combine`] a set of bits into a
//! mask.
//!
//! The commit-3 derive macro computes a type's mask by probing which callback
//! traits it implements and OR-ing in the corresponding bit; this module is the
//! bit-source it draws on. Deriving the mask itself is *not* done here.

use acacia_scripting_core::CallbackMask;

/// One of the eight lifecycle callbacks, in a form that maps to a mask bit and
/// to the corresponding trait/method names.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Callback {
    /// [`crate::Awake`] - `CB_AWAKE`.
    Awake,
    /// [`crate::OnEnable`] - `CB_ON_ENABLE`.
    OnEnable,
    /// [`crate::Start`] - `CB_START`.
    Start,
    /// [`crate::Update`] - `CB_UPDATE`.
    Update,
    /// [`crate::FixedUpdate`] - `CB_FIXED`.
    FixedUpdate,
    /// [`crate::LateUpdate`] - `CB_LATE`.
    LateUpdate,
    /// [`crate::OnDisable`] - `CB_ON_DISABLE`.
    OnDisable,
    /// [`crate::OnDestroy`] - `CB_DESTROY`.
    OnDestroy,
}

impl Callback {
    /// Every callback, in lifecycle order.
    pub const ALL: [Callback; 8] = [
        Callback::Awake,
        Callback::OnEnable,
        Callback::Start,
        Callback::Update,
        Callback::FixedUpdate,
        Callback::LateUpdate,
        Callback::OnDisable,
        Callback::OnDestroy,
    ];

    /// The single `CallbackMask::CB_*` bit for this callback. These are the
    /// engine's bits verbatim - never a second numbering.
    pub const fn mask_bit(self) -> u8 {
        match self {
            Callback::Awake => CallbackMask::CB_AWAKE,
            Callback::OnEnable => CallbackMask::CB_ON_ENABLE,
            Callback::Start => CallbackMask::CB_START,
            Callback::Update => CallbackMask::CB_UPDATE,
            Callback::FixedUpdate => CallbackMask::CB_FIXED,
            Callback::LateUpdate => CallbackMask::CB_LATE,
            Callback::OnDisable => CallbackMask::CB_ON_DISABLE,
            Callback::OnDestroy => CallbackMask::CB_DESTROY,
        }
    }

    /// The trait name, e.g. `"FixedUpdate"`.
    pub const fn trait_name(self) -> &'static str {
        match self {
            Callback::Awake => "Awake",
            Callback::OnEnable => "OnEnable",
            Callback::Start => "Start",
            Callback::Update => "Update",
            Callback::FixedUpdate => "FixedUpdate",
            Callback::LateUpdate => "LateUpdate",
            Callback::OnDisable => "OnDisable",
            Callback::OnDestroy => "OnDestroy",
        }
    }

    /// The required-method name (snake_case), e.g. `"fixed_update"`.
    pub const fn method_name(self) -> &'static str {
        match self {
            Callback::Awake => "awake",
            Callback::OnEnable => "on_enable",
            Callback::Start => "start",
            Callback::Update => "update",
            Callback::FixedUpdate => "fixed_update",
            Callback::LateUpdate => "late_update",
            Callback::OnDisable => "on_disable",
            Callback::OnDestroy => "on_destroy",
        }
    }
}

/// OR a set of mask bits (e.g. [`Callback::mask_bit`] values) into a single
/// [`CallbackMask`].
pub fn combine(bits: impl IntoIterator<Item = u8>) -> CallbackMask {
    CallbackMask(bits.into_iter().fold(0, |acc, bit| acc | bit))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_callback_maps_to_its_engine_bit() {
        assert_eq!(Callback::Awake.mask_bit(), CallbackMask::CB_AWAKE);
        assert_eq!(Callback::OnEnable.mask_bit(), CallbackMask::CB_ON_ENABLE);
        assert_eq!(Callback::Start.mask_bit(), CallbackMask::CB_START);
        assert_eq!(Callback::Update.mask_bit(), CallbackMask::CB_UPDATE);
        assert_eq!(Callback::FixedUpdate.mask_bit(), CallbackMask::CB_FIXED);
        assert_eq!(Callback::LateUpdate.mask_bit(), CallbackMask::CB_LATE);
        assert_eq!(Callback::OnDisable.mask_bit(), CallbackMask::CB_ON_DISABLE);
        assert_eq!(Callback::OnDestroy.mask_bit(), CallbackMask::CB_DESTROY);
    }

    #[test]
    fn bits_are_eight_distinct_powers_of_two() {
        let mut seen = 0u8;
        for cb in Callback::ALL {
            let bit = cb.mask_bit();
            assert_eq!(bit.count_ones(), 1, "{cb:?} bit is not a single bit");
            assert_eq!(seen & bit, 0, "{cb:?} bit overlaps another");
            seen |= bit;
        }
        assert_eq!(seen, CallbackMask::ALL.0);
    }

    #[test]
    fn combine_ors_bits_into_a_mask() {
        let mask = combine([
            Callback::Start.mask_bit(),
            Callback::Update.mask_bit(),
            Callback::OnDestroy.mask_bit(),
        ]);
        assert!(mask.has(CallbackMask::CB_START));
        assert!(mask.has(CallbackMask::CB_UPDATE));
        assert!(mask.has(CallbackMask::CB_DESTROY));
        assert!(!mask.has(CallbackMask::CB_AWAKE));
        assert!(!mask.has(CallbackMask::CB_FIXED));
    }

    #[test]
    fn combine_all_equals_callback_mask_all() {
        let mask = combine(Callback::ALL.iter().map(|cb| cb.mask_bit()));
        assert_eq!(mask, CallbackMask::ALL);
    }

    #[test]
    fn combine_empty_is_none() {
        assert_eq!(combine([]), CallbackMask::NONE);
    }

    #[test]
    fn names_are_trait_and_snake_method() {
        assert_eq!(Callback::FixedUpdate.trait_name(), "FixedUpdate");
        assert_eq!(Callback::FixedUpdate.method_name(), "fixed_update");
        assert_eq!(Callback::OnEnable.trait_name(), "OnEnable");
        assert_eq!(Callback::OnEnable.method_name(), "on_enable");
    }
}
