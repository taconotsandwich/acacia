#![cfg_attr(not(feature = "std"), no_std)]
#![forbid(unsafe_code)]
#![warn(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    clippy::alloc_instead_of_core
)]

//! The host runtime of Rust scripts: the machinery that registers, attaches,
//! runs and tears down Rust script instances in an engine image, and the
//! script model they run.
//!
//! A Rust script is a plain [`Default`]- and [`Clone`]-able struct (the blob
//! column default-constructs each instance and deep-clones it on prototype
//! instantiation). Its authored fields are the script's data; its behaviour is
//! expressed by *opting in* to lifecycle callbacks ([`callbacks`]), mirroring
//! the C# `IAwake` ... `IOnApplicationFocusLost` interfaces one-for-one. A
//! struct that implements none of them is a valid pure-data script. See
//! [`mask`] for how a type's callback set maps onto the engine's
//! `CallbackMask` bits.
//!
//! A script's identity is derived from its Rust path as
//! `<crate>::<TypeIdent>` (the derive macro captures `CARGO_CRATE_NAME` and the
//! struct identifier). The name hashes into the single, cross-language
//! script-identity hash space shared with C# scripts; see [`identity`].
//!
//! This crate carries the script record shapes and the `extern "C"` thunk
//! shapes ([`registry::records`]), the host-side type table that consumes them
//! ([`registry`]), the [`storage`] module that registers each script type as a
//! dynamic ECS blob column, and the [`ctx::ScriptCtx`] a callback programs the
//! world through. Game code does not name this crate: it depends on
//! `acacia-script-rs`, which carries the author-facing `script` module and
//! the `#[script]` and `#[data]` macros, and whose hidden `__private` module
//! forwards the [`export`] items the macro output names. The `plugin` feature
//! compiles [`export`], which holds the linkme slices; only the image a game
//! links turns it on.
//!
//! Nothing here depends on the managed lifecycle machinery in
//! `acacia-scripting-ffi`; the only engine deps are [`acacia_ecs`] and
//! [`acacia_scripting_core`], both strip-survivors.

extern crate alloc;

#[cfg(all(test, not(feature = "std")))]
extern crate std;

#[cfg(all(test, not(feature = "std")))]
#[path = "tests/test_prelude/mod.rs"]
mod test_prelude;

pub mod access;
pub mod application;
pub mod attach;
pub mod behavior;
pub mod bound;
pub mod callbacks;
pub mod ctx;
#[cfg(feature = "std")]
#[doc(hidden)]
pub mod diagnostics;
pub mod engine;
pub mod field_access;
pub mod identity;
#[cfg(any(feature = "std", feature = "plugin"))]
pub mod inspector_keys;
pub mod lifecycle;
pub mod mask;
pub mod methods;
pub mod parallel;
pub mod profiler;
pub mod reference;
pub mod registry;
#[cfg(feature = "replication")]
pub mod replication;
pub mod rpc;
pub mod runners;
pub mod schedule;
pub mod storage;
pub mod teardown;
// The world game tests attach scripts to and drive. Only test builds turn the
// feature on; it needs `std` for the fault observer it fails a test through.
#[cfg(all(feature = "std", feature = "test-harness"))]
pub mod test_harness;
#[cfg(feature = "ui")]
pub mod ui;

// The two renderers of the canonical JSON manifest an image publishes about its
// own scripts - from this image's linked-in records, or from the host tables a
// loaded plugin's manifest was registered into. The document itself is
// `acacia-script-manifest`, which carries no engine dependency, so a consumer
// that only reads a manifest links none of this crate. `serde_json` is std-only,
// so the renderers are.
#[cfg(feature = "std")]
pub mod manifest_json;

// The editor extensions a plugin declares: plain `'static` data appended to
// a linkme distributed slice the editor host walks at startup. Gated on the
// same `plugin` feature as `export` because it carries a `#[used]` slice
// too, and exactly one image in a process may compile one.
#[cfg(feature = "plugin")]
pub mod editor;

// The authored-`#[field]` deserialization support the `#[script]` derive emits
// paths into. Plugin-only: the host consumes each record's deserialize *thunk*,
// never this module directly.
#[cfg(feature = "plugin")]
mod fields;

// The single panic-isolating callback-dispatch primitive shared by attach, the
// stage runners, and teardown. Crate-internal plumbing.
mod invoke;

// `OnEnable` / `OnDisable` at the barrier that lands a script toggle.
pub mod transitions;

// Shared test harness (record builder + world/registry setup) used by the
// runner and teardown integration tests.
#[cfg(test)]
#[path = "tests/test_support/mod.rs"]
mod test_support;

// The parallel-equivalence proof: the same script program run declared vs
// exclusive, asserted to produce observably identical end-world-state.
#[cfg(test)]
#[path = "tests/equivalence/mod.rs"]
mod equivalence;

// The guard-laundering characterization suite and the provenance suite the
// soundness lane fills.
#[cfg(test)]
#[path = "tests/soundness/mod.rs"]
mod soundness;

// The bare-target std-surface guard: every `thread_local!`, `std::sync` and
// `catch_unwind` in this crate's own source must be prose, test-only, or
// carried by a `#[cfg(feature = "std")]` gate, so the aarch64-unknown-none
// no_std check keeps linking the record slices.
#[cfg(all(test, feature = "std"))]
#[path = "tests/nostd_surface.rs"]
mod nostd_surface;

// The producer machinery, gated behind the `plugin` feature. This module
// carries the `#[used]` linkme distributed slice every `#[script]` registers
// into, so exactly one side of the plugin/host boundary may compile it: the
// plugin turns the feature on, while the host runtime links this crate without
// it. Otherwise a statically linked plugin and the host would both define the
// slice in the merged executable, and linkme's duplicate-slice guard aborts the
// process on first slice read.
#[cfg(feature = "plugin")]
pub mod export;

/// Collect every [`ctx::PersistenceTypeSchema`] declared via `#[options]` in this image.
#[cfg(feature = "plugin")]
pub fn collect_linked_options_schemas() -> alloc::vec::Vec<ctx::PersistenceTypeSchema> {
    let mut schemas: alloc::vec::Vec<_> = export::OPTIONS_SCHEMA_BUILDERS.iter().map(|build| build()).collect();
    schemas.sort_by(|left, right| left.name.cmp(&right.name));
    schemas
}

/// Collect every [`acacia_app::RustProjectSettingsClaim`] declared via
/// `#[project_settings("key")]` in this image.
#[cfg(feature = "plugin")]
pub fn collect_linked_project_settings_claims() -> alloc::vec::Vec<acacia_app::RustProjectSettingsClaim<'static>> {
    let mut claims: alloc::vec::Vec<_> = export::PROJECT_SETTINGS_CLAIMS.iter().map(|build| build()).collect();
    claims.sort_by(|left, right| {
        left.key
            .cmp(right.key)
            .then_with(|| left.type_name.cmp(right.type_name))
    });
    claims
}

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;
