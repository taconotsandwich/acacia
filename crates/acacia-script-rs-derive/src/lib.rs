//! Author-facing macros for Rust plugins: `#[script]`, `#[data]`, and
//! `export_scripts!()`.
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
//!
//! # `export_scripts!()`
//!
//! Invoked once in the plugin crate root. Emits the `_acacia_scripts` ABI
//! symbol, whose body walks the script and data distributed slices and returns
//! a pointer to the plugin's `'static`
//! [`ScriptManifest`](acacia_script_rs::abi::ScriptManifest).

extern crate proc_macro;

use proc_macro::TokenStream;
use syn::parse_macro_input;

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

/// Emit the plugin's `_acacia_scripts` manifest symbol. Invoke once, with no
/// arguments, in the plugin crate root.
#[proc_macro]
pub fn export_scripts(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as syn::parse::Nothing);
    let _ = input;
    emit::export_scripts().into()
}
