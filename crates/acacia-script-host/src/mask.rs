//! Mapping the fourteen callback traits onto the engine's callback mask bits.
//!
//! Rust scripts share the engine's [`acacia_scripting_core::CallbackMask`]
//! representation with C#: one `u16`, one bit per lifecycle callback. This
//! module names each callback ([`Callback`]) and maps it to the *exact*
//! `CallbackMask::CB_*` bit, plus a helper to [`combine`] a set of bits into a
//! mask.
//!
//! The derive macro computes a type's mask by probing which callback
//! traits it implements and OR-ing in the corresponding bit; this module is the
//! bit-source it draws on. Deriving the mask itself is *not* done here.

use acacia_scripting_core::CallbackMask;

/// One of the fourteen lifecycle callbacks, in a form that maps to a mask bit and
/// to the corresponding trait/method names.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Callback {
    /// [`crate::callbacks::Awake`] - `CB_AWAKE`.
    Awake,
    /// [`crate::callbacks::OnEnable`] - `CB_ON_ENABLE`.
    OnEnable,
    /// [`crate::callbacks::Start`] - `CB_START`.
    Start,
    /// [`crate::callbacks::Update`] - `CB_UPDATE`.
    Update,
    /// [`crate::callbacks::FixedUpdate`] - `CB_FIXED`.
    FixedUpdate,
    /// [`crate::callbacks::LateUpdate`] - `CB_LATE`.
    LateUpdate,
    /// [`crate::callbacks::OnDisable`] - `CB_ON_DISABLE`.
    OnDisable,
    /// [`crate::callbacks::OnDestroy`] - `CB_DESTROY`.
    OnDestroy,
    /// [`crate::callbacks::OnApplicationQuit`] - `CB_APPLICATION_QUIT`.
    OnApplicationQuit,
    /// [`crate::callbacks::OnApplicationFocusGained`] - `CB_APPLICATION_FOCUS_GAINED`.
    OnApplicationFocusGained,
    /// [`crate::callbacks::OnApplicationFocusLost`] - `CB_APPLICATION_FOCUS_LOST`.
    OnApplicationFocusLost,
    /// [`crate::callbacks::OnApplicationSuspended`] - `CB_APPLICATION_SUSPENDED`.
    OnApplicationSuspended,
    /// [`crate::callbacks::OnApplicationResumed`] - `CB_APPLICATION_RESUMED`.
    OnApplicationResumed,
    /// [`crate::callbacks::OnLowMemory`] - `CB_LOW_MEMORY`.
    OnLowMemory,
}

impl Callback {
    /// Every callback, in lifecycle order.
    pub const ALL: [Callback; 14] = [
        Callback::Awake,
        Callback::OnEnable,
        Callback::Start,
        Callback::Update,
        Callback::FixedUpdate,
        Callback::LateUpdate,
        Callback::OnDisable,
        Callback::OnDestroy,
        Callback::OnApplicationQuit,
        Callback::OnApplicationFocusGained,
        Callback::OnApplicationFocusLost,
        Callback::OnApplicationSuspended,
        Callback::OnApplicationResumed,
        Callback::OnLowMemory,
    ];

    /// The single `CallbackMask::CB_*` bit for this callback. These are the
    /// engine's bits verbatim - never a second numbering.
    pub const fn mask_bit(self) -> u16 {
        match self {
            Callback::Awake => CallbackMask::CB_AWAKE,
            Callback::OnEnable => CallbackMask::CB_ON_ENABLE,
            Callback::Start => CallbackMask::CB_START,
            Callback::Update => CallbackMask::CB_UPDATE,
            Callback::FixedUpdate => CallbackMask::CB_FIXED,
            Callback::LateUpdate => CallbackMask::CB_LATE,
            Callback::OnDisable => CallbackMask::CB_ON_DISABLE,
            Callback::OnDestroy => CallbackMask::CB_DESTROY,
            Callback::OnApplicationQuit => CallbackMask::CB_APPLICATION_QUIT,
            Callback::OnApplicationFocusGained => CallbackMask::CB_APPLICATION_FOCUS_GAINED,
            Callback::OnApplicationFocusLost => CallbackMask::CB_APPLICATION_FOCUS_LOST,
            Callback::OnApplicationSuspended => CallbackMask::CB_APPLICATION_SUSPENDED,
            Callback::OnApplicationResumed => CallbackMask::CB_APPLICATION_RESUMED,
            Callback::OnLowMemory => CallbackMask::CB_LOW_MEMORY,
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
            Callback::OnApplicationQuit => "OnApplicationQuit",
            Callback::OnApplicationFocusGained => "OnApplicationFocusGained",
            Callback::OnApplicationFocusLost => "OnApplicationFocusLost",
            Callback::OnApplicationSuspended => "OnApplicationSuspended",
            Callback::OnApplicationResumed => "OnApplicationResumed",
            Callback::OnLowMemory => "OnLowMemory",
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
            Callback::OnApplicationQuit => "on_application_quit",
            Callback::OnApplicationFocusGained => "on_application_focus_gained",
            Callback::OnApplicationFocusLost => "on_application_focus_lost",
            Callback::OnApplicationSuspended => "on_application_suspended",
            Callback::OnApplicationResumed => "on_application_resumed",
            Callback::OnLowMemory => "on_low_memory",
        }
    }
}

/// OR a set of mask bits (e.g. [`Callback::mask_bit`] values) into a single
/// [`CallbackMask`].
pub fn combine(bits: impl IntoIterator<Item = u16>) -> CallbackMask {
    CallbackMask(bits.into_iter().fold(0, |acc, bit| acc | bit))
}

#[cfg(test)]
#[path = "tests/mask/mod.rs"]
mod tests;
