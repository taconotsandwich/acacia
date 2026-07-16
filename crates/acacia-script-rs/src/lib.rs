//! Rust scripts as first-class equivalents of C# `AcaciaScript`s.
//!
//! A Rust script is a plain, [`Default`]-constructible struct. Its authored
//! fields are the script's data; its behaviour is expressed by *opting in* to
//! lifecycle callbacks. This mirrors the C# model one-for-one:
//!
//! - **Opt-in like C# interfaces.** Each lifecycle callback is a single-method
//!   trait ([`Awake`], [`OnEnable`], [`Start`], [`Update`], [`FixedUpdate`],
//!   [`LateUpdate`], [`OnDisable`], [`OnDestroy`]), exactly mirroring the C#
//!   `IAwake`, `IOnEnable`, ... `IOnDestroy` interfaces. A script implements
//!   only the callbacks it needs; there is no fat base trait to override.
//! - **Zero callbacks is legal.** A struct that implements none of the
//!   lifecycle traits is a perfectly valid script - a pure authored-data
//!   holder, dispatched for nothing. See [`mask`] for how a type's callback set
//!   maps onto the engine's [`acacia_scripting_core::CallbackMask`] bits.
//! - **Names are derived, never authored.** A script's identity is derived from
//!   its Rust path as `<crate>::<TypeIdent>` (the commit-3 derive macro captures
//!   `CARGO_CRATE_NAME` and the struct identifier). The name hashes into the
//!   single, cross-language script-identity hash space shared with C# scripts;
//!   see [`identity`].
//!
//! This crate is the runtime-side substrate only. It carries the versioned
//! plugin ABI ([`abi`]) - the single `_acacia_scripts_v1` symbol, its
//! `repr(C)` manifest, and the `extern "C"` thunk shapes - and the host-side
//! type table that consumes it ([`registry`]). The derive macro (which probes
//! trait impls and emits the manifest + thunks), the blob storage, and the boot
//! wiring land in later commits. Nothing here depends on the managed lifecycle
//! machinery in `acacia-scripting-ffi`; the only deps are [`acacia_ecs`] and
//! [`acacia_scripting_core`], both strip-survivors.

pub mod abi;
pub mod callbacks;
pub mod ctx;
pub mod identity;
pub mod mask;
pub mod registry;

pub use abi::{
    AccessList, AccessName, CallbackThunk, ConstructThunk, DeserializeStatus, DeserializeThunk,
    DropThunk, OptCallbackThunk, ScriptManifest, ScriptRecord, ScriptsManifestFn,
    SCRIPTS_MANIFEST_SYMBOL, SCRIPTS_MANIFEST_SYMBOL_STR, SCRIPT_ABI_VERSION,
};
pub use callbacks::{
    Awake, FixedUpdate, LateUpdate, OnDestroy, OnDisable, OnEnable, Start, Update,
};
pub use ctx::ScriptCtx;
pub use identity::{ScriptName, ScriptNameError, CS_PATH_SEPARATOR, RUST_PATH_SEPARATOR};
pub use mask::{combine, Callback};
pub use registry::{
    ForeignClaim, ForeignClaimTable, ForeignClaims, HostComponentTypeId, NativeScriptRegistry,
    RegistryError, ScriptTypeEntry,
};

// Re-exported so downstream scripts and later commits refer to the one shared
// identity type, never a second copy.
pub use acacia_scripting_core::ScriptTypeId;

#[cfg(test)]
mod tests {
    //! Cross-module contract tests: a realistic script that opts into a subset
    //! of callbacks, and a zero-callback authored-data holder.

    use super::*;

    /// A script that opts into a subset of the lifecycle (Start + Update +
    /// OnDestroy). Compiling this at all is the trait-object/impl contract test.
    #[derive(Default)]
    struct Mover {
        speed: f32,
        started: bool,
        ticks: u32,
        destroyed: bool,
    }

    impl Start for Mover {
        fn start(&mut self, _cx: &mut ScriptCtx) {
            self.started = true;
        }
    }

    impl Update for Mover {
        fn update(&mut self, cx: &mut ScriptCtx) {
            self.ticks += 1;
            self.speed += cx.delta_time();
        }
    }

    impl OnDestroy for Mover {
        fn on_destroy(&mut self, _cx: &mut ScriptCtx) {
            self.destroyed = true;
        }
    }

    /// A struct that implements none of the lifecycle traits. It is a legal
    /// script: a pure authored-data holder. This compiling is the assertion.
    #[derive(Default)]
    struct AuthoredOnly {
        _label: u32,
    }

    fn ctx() -> ScriptCtx {
        ScriptCtx::new(acacia_ecs::Entity::new(3, 1), 0.5, 0.02, 12.0)
    }

    #[test]
    fn subset_script_receives_only_its_callbacks() {
        let mut m = Mover::default();
        let mut cx = ctx();
        m.start(&mut cx);
        m.update(&mut cx);
        m.update(&mut cx);
        m.on_destroy(&mut cx);
        assert!(m.started);
        assert_eq!(m.ticks, 2);
        assert_eq!(m.speed, 1.0);
        assert!(m.destroyed);
    }

    #[test]
    fn zero_callback_struct_is_a_legal_script() {
        // The only thing that matters is that this constructs via Default and
        // needs no lifecycle trait. If it compiles, the contract holds.
        let holder = AuthoredOnly::default();
        assert_eq!(holder._label, 0);
    }
}
