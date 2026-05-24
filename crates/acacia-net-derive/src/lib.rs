//! Derive macros for `acacia-net`.
//!
//! Currently exports:
//! - `#[derive(NetMessage)]` - produces a stable `MessageTypeId` from a path
//!   hash of `module_path!() ++ "::" ++ type_name`.
//! - `#[derive(Replicated)]` - generates serialization, deserialization, and a
//!   per-field diff function for component types intended for network
//!   replication. See the design notes §replication.
//!
//! The hash is computed at proc-macro time via xxh3-64. Avoiding
//! `std::any::TypeId` is required: `TypeId` is documented as not stable across
//! builds, but the wire format requires bit-identical IDs across builds,
//! optimization levels, and host platforms (the design notes, Stable tier).

use proc_macro::TokenStream;
use quote::{format_ident, quote};
use syn::{parse_macro_input, Data, DeriveInput, Fields};
use xxhash_rust::xxh3::xxh3_64;

/// Derive `NetMessage` for a user-defined struct or enum.
///
/// The type must also derive `serde::Serialize` and `serde::Deserialize`.
///
/// Optional attribute:
/// `#[net_message(compress)]` opts into per-message LZ4 (compress feature).
#[proc_macro_derive(NetMessage, attributes(net_message))]
pub fn derive_net_message(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    let ident = &input.ident;
    let ident_str = ident.to_string();

    // Parse `#[net_message(compress)]`.
    let mut compress = false;
    for attr in &input.attrs {
        if attr.path().is_ident("net_message") {
            let _ = attr.parse_nested_meta(|meta| {
                if meta.path.is_ident("compress") {
                    compress = true;
                }
                Ok(())
            });
        }
    }

    let type_name = ident_str.clone();
    let type_name_hash = xxh3_64(type_name.as_bytes());

    let expanded = quote! {
        impl ::acacia_net::core::message::NetMessage for #ident {
            const COMPRESS: bool = #compress;

            fn type_id() -> ::acacia_net::core::message::MessageTypeId {
                static CELL: ::std::sync::OnceLock<::acacia_net::core::message::MessageTypeId> =
                    ::std::sync::OnceLock::new();
                *CELL.get_or_init(|| {
                    ::acacia_net::core::message::MessageTypeId::from_path(
                        module_path!(),
                        #type_name,
                        #type_name_hash,
                    )
                })
            }

            fn type_name() -> &'static str {
                #type_name
            }
        }
    };

    TokenStream::from(expanded)
}

/// Derive `Replicated` for a component type.
///
/// Generates:
/// - `wire_id()` — stable u64 path hash for this replicated type.
/// - `encode_full(&self)` — bincode-serialize the whole value (used for the
///   first delta a receiver sees and for re-baselining after dropped acks).
/// - `decode_full(&[u8])` — inverse of `encode_full`.
/// - `encode_delta(&self, baseline)` — produces a length-prefixed bitmask of
///   changed fields followed by bincode payloads for each changed field, in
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
/// # W5 follow-up: `#[replicated(predict)]`
///
/// The W4.5 review flagged that earlier versions of this derive declared
/// `attributes(replicated)` but never parsed any attribute. The attribute
/// declaration has been removed in W4.5 so a user writing
/// `#[replicated(predict)]` gets a clear "unknown attribute" error rather
/// than a silent ignore. W5 will land the `predict` flag and emit the
/// corresponding `impl Predicted` block (or a marker trait that the
/// prediction module's plugin consumes); see `prediction/predicted.rs`.
#[proc_macro_derive(Replicated)]
pub fn derive_replicated(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    let ident = &input.ident;
    let ident_str = ident.to_string();

    // Compute a stable wire id at proc-macro time. Combine module_path at
    // consumer's compile site like NetMessage does.
    let type_name_hash = xxh3_64(ident_str.as_bytes());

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
                return syn::Error::new_spanned(
                    ident,
                    "Replicated requires at least one field (got unit struct)",
                )
                .to_compile_error()
                .into();
            }
        },
        Data::Enum(_) | Data::Union(_) => {
            return syn::Error::new_spanned(
                ident,
                "Replicated only supports structs with named fields",
            )
            .to_compile_error()
            .into();
        }
    };

    if fields.len() > 64 {
        return syn::Error::new_spanned(
            ident,
            "Replicated supports at most 64 fields per type (W4 limit)",
        )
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
    // `decode_bounded_from_str` helper (which uses `bounded_bincode_options`
    // with `with_limit(MAX_FRAME_BYTES)`) instead of bincode's standalone
    // `deserialize_from`, which has no upper bound on declared sequence
    // lengths. Crafted `Vec<_>` field headers can no longer drive a
    // 1e6-element pre-allocation; the limit is shared with `decode_full`
    // below and the top-level frame decoder in `core::codec`.
    let decode_branches = field_names
        .iter()
        .zip(field_byte_idx.iter())
        .zip(field_bit_idx.iter())
        .map(|((name, byte), bit)| {
            quote! {
                if mask[#byte] & (1u8 << #bit) != 0 {
                    let value: _ = ::acacia_net::core::codec::decode_bounded_from_str(&mut cursor)
                        .map_err(|e| format!("apply_delta field {}: {}", stringify!(#name), e))?;
                    self.#name = value;
                }
            }
        })
        .collect::<Vec<_>>();

    // Helper variables.
    let field_name_strs: Vec<String> = field_names.iter().map(|n| n.to_string()).collect();

    let expanded = quote! {
        impl ::acacia_net::replication::Replicated for #ident {
            fn wire_id() -> ::acacia_net::replication::ReplicatedTypeId {
                static CELL: ::std::sync::OnceLock<::acacia_net::replication::ReplicatedTypeId> =
                    ::std::sync::OnceLock::new();
                *CELL.get_or_init(|| {
                    ::acacia_net::replication::ReplicatedTypeId::from_path(
                        module_path!(),
                        #ident_str,
                        #type_name_hash,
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

            fn encode_full(&self) -> ::std::vec::Vec<u8> {
                ::bincode::serialize(self).expect("Replicated::encode_full: bincode")
            }

            fn decode_full(bytes: &[u8]) -> ::std::result::Result<Self, ::std::string::String> {
                // W10 M4: route through `decode_bounded_str` so a crafted
                // `Vec<_>` length header in the full snapshot cannot drive
                // a large pre-allocation. Same wire format (fixed-int +
                // allow-trailing) as bincode's standalone `deserialize`.
                ::acacia_net::core::codec::decode_bounded_str::<Self>(bytes)
            }

            fn encode_delta(&self, baseline: &Self) -> ::std::option::Option<::std::vec::Vec<u8>> {
                let mut mask = [0u8; #n_mask_bytes];
                let mut payload: ::std::vec::Vec<u8> = ::std::vec::Vec::new();
                let mut any = false;
                #(
                    if self.#field_names != baseline.#field_names {
                        mask[#field_byte_idx] |= 1u8 << #field_bit_idx;
                        ::bincode::serialize_into(&mut payload, &self.#field_names)
                            .expect("Replicated::encode_delta: bincode");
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

            fn apply_delta(&mut self, bytes: &[u8]) -> ::std::result::Result<(), ::std::string::String> {
                if bytes.len() < #n_mask_bytes {
                    return ::std::result::Result::Err(::std::format!(
                        "apply_delta: short buffer ({} < {})",
                        bytes.len(),
                        #n_mask_bytes
                    ));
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
/// - `impl ::acacia_net::rpc::ServerRpcMarker for T` (zero-method tag).
///
/// The marker trait is used by `RpcPlugin::register_server_rpc::<T>()` so
/// the API can refuse non-RPC types at compile time; the wire format is the
/// plain `NetMessage` layout.
///
/// The user must still derive `serde::Serialize + serde::Deserialize`.
///
/// Optional attributes (forwarded to `NetMessage`):
/// `#[server_rpc(compress)]` opts into per-message LZ4 (compress feature).
///
/// Channel kind defaults to `ReliableOrdered` (spec: reliable for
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
/// - `impl ::acacia_net::rpc::ClientRpcMarker for T`.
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

    // Parse `#[server_rpc(compress)]` / `#[client_rpc(compress)]`.
    let mut compress = false;
    for attr in &input.attrs {
        if attr.path().is_ident(attr_name) {
            let _ = attr.parse_nested_meta(|meta| {
                if meta.path.is_ident("compress") {
                    compress = true;
                }
                Ok(())
            });
        }
    }

    let type_name = ident_str.clone();
    let type_name_hash = xxh3_64(type_name.as_bytes());

    let marker_path = match kind {
        RpcKind::Server => quote! { ::acacia_net::rpc::ServerRpcMarker },
        RpcKind::Client => quote! { ::acacia_net::rpc::ClientRpcMarker },
    };

    let expanded = quote! {
        impl ::acacia_net::core::message::NetMessage for #ident {
            const COMPRESS: bool = #compress;

            fn type_id() -> ::acacia_net::core::message::MessageTypeId {
                static CELL: ::std::sync::OnceLock<::acacia_net::core::message::MessageTypeId> =
                    ::std::sync::OnceLock::new();
                *CELL.get_or_init(|| {
                    ::acacia_net::core::message::MessageTypeId::from_path(
                        module_path!(),
                        #type_name,
                        #type_name_hash,
                    )
                })
            }

            fn type_name() -> &'static str {
                #type_name
            }
        }

        impl #marker_path for #ident {}
    };

    TokenStream::from(expanded)
}
