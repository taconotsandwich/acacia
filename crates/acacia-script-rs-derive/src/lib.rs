//! Author-facing macros for Rust scripts: `#[script]` and `export_scripts!()`.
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
//!   `#[script(rename = "old::Name")]` *replaces* the derived name and exists
//!   only as a migration escape hatch (the analog of C# `[RenamedFrom]`).
//! - Auto-registers the type into a `linkme` distributed slice, so there is no
//!   manual type list to maintain and no forgotten-registration failure mode.
//! - Detects, via autoref-specialization probes against the eight lifecycle
//!   callback traits, which callbacks the type implements, and emits `Some`
//!   dispatch thunks plus the matching mask bits for exactly those (an
//!   unimplemented callback is `None` with its mask bit clear).
//! - Accepts declared-access grammar
//!   `#[script(access(read(A, B), write(C), resource_read(D), resource_write(E)))]`
//!   and emits the name lists into the record (host-side resolution happens at
//!   registration; all-empty is today's default: an *exclusive* script).
//!
//! # `export_scripts!()`
//!
//! Invoked once in the plugin crate root. Emits the `_acacia_scripts_v1` ABI
//! symbol, whose body walks the distributed slice and returns a pointer to the
//! plugin's `'static` [`ScriptManifest`](acacia_script_rs::abi::ScriptManifest).

extern crate proc_macro;

use proc_macro::TokenStream;
use syn::parse_macro_input;

mod emit;
mod parse;

use parse::ScriptInput;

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

/// Emit the plugin's `_acacia_scripts_v1` manifest symbol. Invoke once, with no
/// arguments, in the plugin crate root.
#[proc_macro]
pub fn export_scripts(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as syn::parse::Nothing);
    let _ = input;
    emit::export_scripts().into()
}
