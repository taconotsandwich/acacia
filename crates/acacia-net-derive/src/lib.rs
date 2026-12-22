//! Procedural macros for `acacia-net`.
//!
//! - `#[derive(NetMessage)]` - produces a stable `MessageTypeId` from a hash
//!   of `module_path!() ++ "::" ++ type_name`, or of the C# name
//!   `namespace ++ "." ++ type_name` when a wire namespace is given.
//! - `#[derive(NetWire)]` - writes the wire codec and RPC signature of a
//!   struct or fieldless enum that RPCs exchange with C# peers.
//! - `#[network_methods]` - generates the registration, receivers and senders
//!   of a native script's RPCs, which `#[server_rpc]` and `#[client_rpc]` mark
//!   in the impl it is on.
//!
//! Avoiding `std::any::TypeId` is required: `TypeId` is documented as not
//! stable across builds, but the wire format requires bit-identical IDs across
//! builds, optimization levels, and host platforms.
//!
//! The `NetMessage` expansion does not emit unsafe code into downstream
//! crates.

#![forbid(unsafe_code)]

use crate::paths::NET;
use proc_macro::TokenStream;
use quote::quote;
use syn::{DeriveInput, parse_macro_input};

#[cfg(doctest)]
#[path = "tests/message_diagnostics.rs"]
mod message_diagnostics;
mod net_serializable;
mod net_wire;
mod network_methods;
mod paths;

/// Derive `NetWire` for a struct with named fields or a fieldless enum, so
/// RPCs can exchange it with C# peers. Serialization for non-network uses is independent.
///
/// `#[net_wire(name = "...")]` on a field or variant gives the C# name when
/// it is not the Rust name (in PascalCase, for a field).
/// Use `#[net_wire(payload)]` for message fields that need no RPC signature.
#[proc_macro_derive(NetWire, attributes(net_wire))]
pub fn derive_net_wire(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    net_wire::expand(input)
        .unwrap_or_else(|error| error.to_compile_error())
        .into()
}

/// Derive the wire impls of a struct that writes and reads itself through a
/// hand-written `NetSerializable` impl, as a C# `INetSerializable` struct
/// does. The derive delegates directly to the hand-written methods.
///
/// `#[net_serializable(name = "...")]` gives the C# type's full name, which
/// the RPC signature names; the Rust path names it otherwise.
#[proc_macro_derive(NetSerializable, attributes(net_serializable))]
pub fn derive_net_serializable(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    net_serializable::expand(input)
        .unwrap_or_else(|error| error.to_compile_error())
        .into()
}

/// Generate entity RPC registration, receivers, and senders for native scripts.
#[proc_macro_attribute]
pub fn network_methods(args: TokenStream, input: TokenStream) -> TokenStream {
    if !args.is_empty() {
        return syn::Error::new(
            proc_macro2::Span::call_site(),
            "put network_contract on #[script]; #[network_methods] takes no arguments",
        )
        .to_compile_error()
        .into();
    }
    let input = parse_macro_input!(input as syn::ItemImpl);
    network_methods::expand(input)
        .unwrap_or_else(|error| error.to_compile_error())
        .into()
}

/// Mark a method in a `#[network_methods]` impl as an RPC from a client to the server.
///
/// `#[network_methods]` reads and removes the attribute, so it needs no import of its own there.
/// Anywhere else it is a compile error.
#[proc_macro_attribute]
pub fn server_rpc(_args: TokenStream, item: TokenStream) -> TokenStream {
    network_methods::misplaced("server_rpc", item.into()).into()
}

/// Mark a method in a `#[network_methods]` impl as an RPC from the server to the clients that its
/// `target` names.
///
/// `#[network_methods]` reads and removes the attribute, so it needs no import of its own there.
/// Anywhere else it is a compile error.
#[proc_macro_attribute]
pub fn client_rpc(_args: TokenStream, item: TokenStream) -> TokenStream {
    network_methods::misplaced("client_rpc", item.into()).into()
}

/// Derive `NetMessage` for a user-defined struct or enum.
///
/// Fields encode through `NetWire` in declaration order.
///
/// Optional attributes:
/// - `#[net_message(compress)]` opts into per-message LZ4 (compress feature).
/// - `#[net_message(namespace = "Game.Contracts")]` gives the type the id of
///   the C# type `Game.Contracts.<TypeName>`.
#[proc_macro_derive(NetMessage, attributes(net_message))]
pub fn derive_net_message(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    expand_message(&input)
        .unwrap_or_else(|error| error.to_compile_error())
        .into()
}

fn expand_message(input: &DeriveInput) -> syn::Result<proc_macro2::TokenStream> {
    let ident = &input.ident;
    if !input.generics.params.is_empty() || input.generics.where_clause.is_some() {
        return Err(syn::Error::new_spanned(
            ident,
            "generic messages must provide their own NetMessage type id",
        ));
    }
    let attributes = parse_message_attrs(input)?;
    let type_name = ident.to_string();
    let compress = attributes.compress;
    let type_id = attributes.message_type_id(&type_name);

    let payload = net_wire::message(input)?;
    Ok(quote! {
        #payload
        impl #NET::NetMessageEngine for #ident {
            const COMPRESS: bool = #compress;

            fn type_id() -> #NET::MessageTypeId {
                static CELL: ::std::sync::OnceLock<#NET::MessageTypeId> =
                    ::std::sync::OnceLock::new();
                *CELL.get_or_init(|| #type_id)
            }

            fn type_name() -> &'static str {
                #type_name
            }
        }
        impl #NET::NetMessage for #ident {}
    })
}

struct MessageAttributes {
    compress: bool,
    namespace: Option<syn::LitStr>,
}

impl MessageAttributes {
    /// The `MessageTypeId` expression: `module_path!()::TypeName` for a Rust
    /// type, or the C# canonical name `Namespace.TypeName` when a wire
    /// namespace is given, so the type shares the C# type's id.
    fn message_type_id(&self, type_name: &str) -> proc_macro2::TokenStream {
        match &self.namespace {
            Some(namespace) => {
                let name = syn::LitStr::new(&format!("{}.{}", namespace.value(), type_name), namespace.span());
                quote! { #NET::MessageTypeId::from_type_name(#name) }
            }
            None => quote! {
                #NET::MessageTypeId::from_path(module_path!(), #type_name)
            },
        }
    }
}

fn parse_message_attrs(input: &DeriveInput) -> Result<MessageAttributes, syn::Error> {
    let mut compress = false;
    let mut namespace = None;
    let mut error: Option<syn::Error> = None;

    for attr in &input.attrs {
        if !attr.path().is_ident("net_message") {
            continue;
        }
        if let Err(e) = attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("namespace") {
                if namespace.is_some() {
                    return Err(meta.error("namespace may only be declared once"));
                }
                namespace = Some(meta.value()?.parse::<syn::LitStr>()?);
                return Ok(());
            }
            if meta.path.is_ident("compress") {
                compress = true;
                return Ok(());
            }
            Err(meta.error("unsupported #[net_message] attribute"))
        }) {
            if let Some(existing) = &mut error {
                existing.combine(e);
            } else {
                error = Some(e);
            }
        }
    }

    match error {
        Some(e) => Err(e),
        None => Ok(MessageAttributes { compress, namespace }),
    }
}
