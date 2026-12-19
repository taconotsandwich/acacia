//! Derive macros for `acacia-net`.
//!
//! Currently exports:
//! - `#[derive(NetMessage)]` - produces a stable `MessageTypeId` from a hash
//!   of `module_path!() ++ "::" ++ type_name`, or of the C# name
//!   `namespace ++ "." ++ type_name` when a wire namespace is given.
//! - `#[derive(NetWire)]` - writes the wire codec and RPC signature of a
//!   struct or fieldless enum that RPCs exchange with C# peers.
//! - `#[derive(Replicated)]` - generates serialization, deserialization, and a
//!   per-field diff function for component types intended for network
//!   replication.
//!
//! Avoiding `std::any::TypeId` is required: `TypeId` is documented as not
//! stable across builds, but the wire format requires bit-identical IDs across
//! builds, optimization levels, and host platforms.
//!
//! The `NetMessage` and `Replicated` expansions do not emit unsafe code into
//! downstream crates.

#![forbid(unsafe_code)]

use crate::paths::NET;
use proc_macro::TokenStream;
use quote::{format_ident, quote};
use syn::{Data, DeriveInput, Fields, parse_macro_input};

mod net_serializable;
mod net_wire;
mod network_methods;
mod paths;

/// Derive `NetWire` for a struct with named fields or a fieldless enum, so
/// RPCs can exchange it with C# peers. Serialization for non-network uses is independent.
///
/// `#[net_wire(name = "...")]` on a field or variant gives the C# name when
/// it is not the Rust name (in PascalCase, for a field).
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
    let ident = &input.ident;
    let ident_str = ident.to_string();

    let attributes = match parse_wire_attrs(&input, "net_message", true) {
        Ok(attributes) => attributes,
        Err(e) => return e.to_compile_error().into(),
    };

    let type_name = ident_str.clone();
    let compress = attributes.compress;
    let type_id = attributes.message_type_id(&type_name);

    let payload = net_wire::message(&input).unwrap_or_else(|error| error.to_compile_error());
    let expanded = quote! {
        #payload
        impl #NET::core::message::NetMessage for #ident {
            const COMPRESS: bool = #compress;

            fn type_id() -> #NET::core::message::MessageTypeId {
                static CELL: ::std::sync::OnceLock<#NET::core::message::MessageTypeId> =
                    ::std::sync::OnceLock::new();
                *CELL.get_or_init(|| #type_id)
            }

            fn type_name() -> &'static str {
                #type_name
            }
        }
    };

    TokenStream::from(expanded)
}

struct WireAttributes {
    compress: bool,
    namespace: Option<syn::LitStr>,
}

impl WireAttributes {
    /// The `MessageTypeId` expression: `module_path!()::TypeName` for a Rust
    /// type, or the C# canonical name `Namespace.TypeName` when a wire
    /// namespace is given, so the type shares the C# type's id.
    fn message_type_id(&self, type_name: &str) -> proc_macro2::TokenStream {
        match &self.namespace {
            Some(namespace) => {
                let name = syn::LitStr::new(&format!("{}.{}", namespace.value(), type_name), namespace.span());
                quote! { #NET::core::message::MessageTypeId::from_type_name(#name) }
            }
            None => quote! {
                #NET::core::message::MessageTypeId::from_path(module_path!(), #type_name)
            },
        }
    }
}

fn parse_wire_attrs(input: &DeriveInput, attr_name: &str, allow_compress: bool) -> Result<WireAttributes, syn::Error> {
    let mut compress = false;
    let mut namespace = None;
    let mut error: Option<syn::Error> = None;

    for attr in &input.attrs {
        if !attr.path().is_ident(attr_name) {
            continue;
        }
        if let Err(e) = attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("namespace") && allow_compress {
                if namespace.is_some() {
                    return Err(meta.error("namespace may only be declared once"));
                }
                namespace = Some(meta.value()?.parse::<syn::LitStr>()?);
                return Ok(());
            }
            if meta.path.is_ident("compress") {
                if !allow_compress {
                    return Err(meta.error(format!("`compress` is not supported on #[{attr_name}]")));
                }
                compress = true;
                return Ok(());
            }
            Err(meta.error(format!("unsupported #[{attr_name}] attribute")))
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
        None => Ok(WireAttributes { compress, namespace }),
    }
}

/// Derive `Replicated` for a component type.
///
/// Generates:
/// - `wire_id()` — stable u64 path hash for this replicated type.
/// - `encode_full_into(&self, out)` — append the postcard-serialized whole
///   value (used for the first delta a receiver sees and for re-baselining
///   after dropped acks).
/// - `decode_full(&[u8])` — inverse of `encode_full_into`.
/// - `encode_delta(&self, baseline)` — produces a length-prefixed bitmask of
///   changed fields followed by postcard payloads for each changed field, in
///   declaration order. Returns `None` when nothing changed (caller can skip).
/// - `apply_delta(&mut self, &[u8])` — reads the bitmask + per-field payloads
///   and writes them into `self`. Unchanged fields are left untouched.
///
/// Field bitmask width: ceil(field_count / 8) bytes, little-endian, with
/// field 0 at bit 0 of byte 0. Up to 64 fields per type are supported in the
/// W4 cut (the macro emits a compile error if the type has more).
///
/// The type must also derive `serde::Serialize` and `serde::Deserialize`. Each
/// field's type must implement `serde::Serialize + serde::Deserialize +
/// PartialEq`. Enum/tuple-struct variants are not yet supported.
///
#[proc_macro_derive(Replicated, attributes(replicated))]
pub fn derive_replicated(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    let ident = &input.ident;
    let ident_str = ident.to_string();
    if let Err(e) = parse_wire_attrs(&input, "replicated", false) {
        return e.to_compile_error().into();
    }

    let fields = match &input.data {
        Data::Struct(s) => match &s.fields {
            Fields::Named(named) => named.named.iter().collect::<Vec<_>>(),
            Fields::Unnamed(_) => {
                return syn::Error::new_spanned(
                    ident,
                    "Replicated only supports structs with named fields (got tuple struct)",
                )
                .to_compile_error()
                .into();
            }
            Fields::Unit => {
                return syn::Error::new_spanned(ident, "Replicated requires at least one field (got unit struct)")
                    .to_compile_error()
                    .into();
            }
        },
        Data::Enum(_) | Data::Union(_) => {
            return syn::Error::new_spanned(ident, "Replicated only supports structs with named fields")
                .to_compile_error()
                .into();
        }
    };

    if fields.len() > 64 {
        return syn::Error::new_spanned(ident, "Replicated supports at most 64 fields per type (W4 limit)")
            .to_compile_error()
            .into();
    }
    if fields.is_empty() {
        return syn::Error::new_spanned(ident, "Replicated requires at least one field")
            .to_compile_error()
            .into();
    }

    let n_fields = fields.len();
    let n_mask_bytes = n_fields.div_ceil(8);

    let field_names: Vec<&syn::Ident> = fields.iter().map(|f| f.ident.as_ref().unwrap()).collect();
    let field_indices: Vec<usize> = (0..n_fields).collect();
    let field_byte_idx: Vec<usize> = field_indices.iter().map(|i| i / 8).collect();
    let field_bit_idx: Vec<u8> = field_indices.iter().map(|i| (i % 8) as u8).collect();

    // Decode branches per field. We emit a sequential match on the bitmask bits.
    //
    // W10 M4 hardening: per-field decode goes through the shared
    // `take_bounded_value` helper. It rejects a cursor larger than the frame
    // payload cap before postcard reads it, and postcard withholds sequence
    // allocation hints that exceed the remaining capped input. Crafted
    // `Vec<_>` headers therefore cannot drive a large pre-allocation.
    let decode_branches = field_names
        .iter()
        .zip(field_byte_idx.iter())
        .zip(field_bit_idx.iter())
        .map(|((name, byte), bit)| {
            quote! {
                if mask[#byte] & (1u8 << #bit) != 0 {
                    let value: _ = #NET::core::codec::take_bounded_value(&mut cursor)
                        .map_err(|source| #NET::core::codec::ReplicationCodecError::DeltaField {
                            field: stringify!(#name),
                            source: ::std::boxed::Box::new(source),
                        })?;
                    self.#name = value;
                }
            }
        })
        .collect::<Vec<_>>();

    // Helper variables.
    let field_name_strs: Vec<String> = field_names.iter().map(|n| n.to_string()).collect();

    let net_root = NET;
    let expanded = quote! {
        impl #NET::replication::Replicated for #ident {
            fn wire_id() -> #NET::replication::ReplicatedTypeId {
                static CELL: ::std::sync::OnceLock<#NET::replication::ReplicatedTypeId> =
                    ::std::sync::OnceLock::new();
                *CELL.get_or_init(|| {
                    #NET::replication::ReplicatedTypeId::from_path(
                        module_path!(),
                        #ident_str,
                    )
                })
            }

            fn wire_type_name() -> &'static str {
                #ident_str
            }

            fn field_count() -> usize {
                #n_fields
            }

            fn field_names() -> &'static [&'static str] {
                &[ #( #field_name_strs ),* ]
            }

            fn encode_full_into(&self, out: &mut ::std::vec::Vec<u8>) {
                #NET::core::codec::encode_bounded_value_into(self, out)
                    .expect("Replicated::encode_full_into: postcard");
            }

            fn decode_full(
                bytes: &[u8],
            ) -> ::std::result::Result<Self, #NET::core::codec::ReplicationCodecError> {
                // W10 M4: route through `decode_bounded_value` so a crafted
                // `Vec<_>` length header in the full snapshot cannot drive
                // a large pre-allocation. Trailing bytes remain accepted for
                // the replication framing contract.
                #NET::core::codec::decode_bounded_value::<Self>(bytes)
            }

            fn encode_delta(&self, baseline: &Self) -> ::std::option::Option<::std::vec::Vec<u8>> {
                let mut mask = [0u8; #n_mask_bytes];
                let mut payload: ::std::vec::Vec<u8> = ::std::vec::Vec::new();
                let mut any = false;
                #(
                    if self.#field_names != baseline.#field_names {
                        mask[#field_byte_idx] |= 1u8 << #field_bit_idx;
                        #net_root::core::codec::encode_bounded_value_into(
                            &self.#field_names,
                            &mut payload,
                        )
                        .expect("Replicated::encode_delta: postcard");
                        any = true;
                    }
                )*
                if !any {
                    return ::std::option::Option::None;
                }
                let mut out = ::std::vec::Vec::with_capacity(#n_mask_bytes + payload.len());
                out.extend_from_slice(&mask);
                out.extend_from_slice(&payload);
                ::std::option::Option::Some(out)
            }

            fn apply_delta(
                &mut self,
                bytes: &[u8],
            ) -> ::std::result::Result<(), #NET::core::codec::ReplicationCodecError> {
                if bytes.len() < #n_mask_bytes {
                    return ::std::result::Result::Err(
                        #NET::core::codec::ReplicationCodecError::ShortDeltaBuffer {
                            length: bytes.len(),
                            mask_bytes: #n_mask_bytes,
                        },
                    );
                }
                let (mask_slice, rest) = bytes.split_at(#n_mask_bytes);
                let mut mask = [0u8; #n_mask_bytes];
                mask.copy_from_slice(mask_slice);
                let mut cursor = rest;
                #( #decode_branches )*
                ::std::result::Result::Ok(())
            }
        }
    };

    // Suppress unused name (compiler warns when we don't refer to it elsewhere).
    let _ = format_ident!("_unused_{}", ident);

    TokenStream::from(expanded)
}

// ---------------------------------------------------------------------------
// ServerRpc / ClientRpc derives.
// ---------------------------------------------------------------------------

/// Derive `ServerRpc` for a user-defined struct or enum.
///
/// A `ServerRpc` is a typed event sent **from a client to the server**. The
/// derive emits:
/// - `impl NetMessage for T` (identical to `#[derive(NetMessage)]`).
/// - `impl acacia_net::rpc::ServerRpcMarker for T` (zero-method tag).
///
/// The marker trait is used by `RpcPlugin::register_server_rpc::<T>()` so
/// the API can refuse non-RPC types at compile time; the wire format is the
/// plain `NetMessage` layout.
///
/// Fields encode through `NetWire` in declaration order.
///
/// Optional attributes (forwarded to `NetMessage`):
/// - `#[server_rpc(compress)]` opts into per-message LZ4 (compress feature).
///
/// Channel kind defaults to `ReliableOrdered` (reliable for
/// state-changing RPCs). A future `#[server_rpc(channel = "Unreliable")]`
/// knob is a W5+ TODO.
#[proc_macro_derive(ServerRpc, attributes(server_rpc))]
pub fn derive_server_rpc(input: TokenStream) -> TokenStream {
    derive_rpc(input, RpcKind::Server)
}

/// Derive `ClientRpc` for a user-defined struct or enum.
///
/// A `ClientRpc` is a typed event sent **from the server to client(s)** via
/// an `RpcTarget`. The derive emits:
/// - `impl NetMessage for T`.
/// - `impl acacia_net::rpc::ClientRpcMarker for T`.
///
/// Same attribute knobs as [`ServerRpc`].
#[proc_macro_derive(ClientRpc, attributes(client_rpc))]
pub fn derive_client_rpc(input: TokenStream) -> TokenStream {
    derive_rpc(input, RpcKind::Client)
}

#[derive(Clone, Copy)]
enum RpcKind {
    Server,
    Client,
}

fn derive_rpc(input: TokenStream, kind: RpcKind) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    let ident = &input.ident;
    let ident_str = ident.to_string();

    let attr_name = match kind {
        RpcKind::Server => "server_rpc",
        RpcKind::Client => "client_rpc",
    };

    let attributes = match parse_wire_attrs(&input, attr_name, true) {
        Ok(attributes) => attributes,
        Err(e) => return e.to_compile_error().into(),
    };

    let type_name = ident_str.clone();
    let compress = attributes.compress;
    let type_id = attributes.message_type_id(&type_name);

    let marker_path = match kind {
        RpcKind::Server => quote! { #NET::rpc::ServerRpcMarker },
        RpcKind::Client => quote! { #NET::rpc::ClientRpcMarker },
    };

    let payload = net_wire::message(&input).unwrap_or_else(|error| error.to_compile_error());
    let expanded = quote! {
        #payload
        impl #NET::core::message::NetMessage for #ident {
            const COMPRESS: bool = #compress;

            fn type_id() -> #NET::core::message::MessageTypeId {
                static CELL: ::std::sync::OnceLock<#NET::core::message::MessageTypeId> =
                    ::std::sync::OnceLock::new();
                *CELL.get_or_init(|| #type_id)
            }

            fn type_name() -> &'static str {
                #type_name
            }
        }

        impl #marker_path for #ident {}
    };

    TokenStream::from(expanded)
}
