//! Author-facing macros for Rust plugins: `#[script]` and `#[data]`.
//!
//! This is the surface game code actually touches. It emits *no* runtime types
//! of its own - every path it generates funnels through
//! `::acacia_script_rs::__private::*`, so a plugin crate depends only on
//! `acacia-script-rs` (and never directly on `linkme` or the ABI internals).
//!
//! # `#[script]`
//!
//! An attribute on a `Default`-constructible struct. It leaves the struct
//! otherwise untouched (only stripping any `#[field]` markers) and:
//!
//! - Derives the script's identity name as `<crate>::<TypeIdent>` from
//!   `CARGO_CRATE_NAME` and the struct identifier - names are never authored.
//! - Auto-registers the type into a `linkme` distributed slice, so there is no
//!   manual type list to maintain and no forgotten-registration failure mode.
//! - Detects, via autoref-specialization probes against the eight lifecycle
//!   callback traits, which callbacks the type implements, and emits `Some`
//!   dispatch thunks plus the matching mask bits for exactly those (an
//!   unimplemented callback is `None` with its mask bit clear).
//! - Accepts declared-access grammar
//!   `#[script(access(read(A, B), write(C), resource_read(D), resource_write(E),
//!   event_read(F)))]` and emits the name lists into the record (host-side
//!   resolution happens at registration; all-empty is today's default: an
//!   *exclusive* script). `event_read` has no `event_write` counterpart - a
//!   script observes engine events, it does not publish them.
//! - Accepts `#[script(requires(A, B))]`, the scripts and engine components the
//!   script needs on its entity, and records each type's component name.
//!   Attaching the script adds whichever of them the entity lacks, with their
//!   defaults.
//!
//! # `#[data]`
//!
//! An argument-free attribute on a `Default`-constructible data-asset struct.
//! Like `#[script]`, it derives the type name, strips and publishes `#[field]`
//! members in declaration order, emits authored-field deserialization and
//! baked defaults, and auto-registers the type. The expansion implements
//! `Resource` and `Asset`; `Asset::TYPE_NAME` is the catalog id
//! `<crate>.<ascii-lowercased TypeIdent>`. It does not implement `Component` or
//! emit script access, scheduling, callback, or dispatch machinery.

extern crate proc_macro;

use proc_macro::TokenStream;

mod emit;
mod parse;

use parse::{DataInput, ScriptInput};

/// Mark a struct as a Rust script and auto-register it. See the crate docs for
/// the attribute grammar. Requires `Default`; names are derived, not authored.
#[proc_macro_attribute]
pub fn script(attr: TokenStream, item: TokenStream) -> TokenStream {
    let attr = proc_macro2::TokenStream::from(attr);
    let item = proc_macro2::TokenStream::from(item);
    match ScriptInput::parse(attr, item) {
        Ok(input) => emit::script(&input).into(),
        Err(err) => err.to_compile_error().into(),
    }
}

/// Mark a struct as a Rust data-asset type and auto-register it. Takes no
/// arguments; requires `Default`, `Send`, `Sync`, and `'static`, but not
/// `Clone`. Names are derived, not authored.
#[proc_macro_attribute]
pub fn data(attr: TokenStream, item: TokenStream) -> TokenStream {
    let attr = proc_macro2::TokenStream::from(attr);
    let item = proc_macro2::TokenStream::from(item);
    match DataInput::parse(attr, item) {
        Ok(input) => emit::data(&input).into(),
        Err(err) => err.to_compile_error().into(),
    }
}
