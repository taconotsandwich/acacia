//! `#[derive(NetSerializable)]`: the wire impls of a struct that writes and
//! reads itself through a hand-written `NetSerializable` impl, as a C#
//! `INetSerializable` struct does. The serde impls hand the value to that
//! impl, so it travels inline with no length prefix, and the RPC signature
//! names it `netserializable<Name>`: the C# type's full name from
//! `#[net_serializable(name = "...")]`, or the Rust path.

use proc_macro2::TokenStream;
use quote::quote;
use syn::{Attribute, Data, DeriveInput, LitStr};

pub fn expand(input: DeriveInput) -> syn::Result<TokenStream> {
    if !input.generics.params.is_empty() || input.generics.where_clause.is_some() {
        return Err(syn::Error::new_spanned(
            &input.generics,
            "NetSerializable types cannot be generic",
        ));
    }
    if !matches!(input.data, Data::Struct(_)) {
        return Err(syn::Error::new_spanned(
            &input.ident,
            "NetSerializable types are structs, as C# INetSerializable types are",
        ));
    }
    let ident = &input.ident;
    let signature = match name(&input.attrs)? {
        Some(name) => {
            let text = format!("netserializable<{name}>");
            quote!(#text)
        }
        None => quote!(concat!(
            "netserializable<",
            module_path!(),
            "::",
            stringify!(#ident),
            ">"
        )),
    };
    let wire = quote!(::acacia_net::rpc::wire);
    let codec = quote!(::acacia_net::rpc::net_serializable);
    let serde = quote!(#wire::__serde);
    Ok(quote! {
        impl #wire::NetWire for #ident {
            fn shape() -> #wire::WireShape {
                #wire::WireShape::Text(#signature)
            }
        }

        impl #wire::VecElement for #ident {}

        impl #wire::OptionElement for #ident {}

        impl #serde::Serialize for #ident {
            fn serialize<__S: #serde::Serializer>(&self, serializer: __S) -> ::core::result::Result<__S::Ok, __S::Error> {
                #codec::serialize(self, serializer)
            }
        }

        impl<'de> #serde::Deserialize<'de> for #ident {
            fn deserialize<__D: #serde::Deserializer<'de>>(deserializer: __D) -> ::core::result::Result<Self, __D::Error> {
                #codec::deserialize(deserializer)
            }
        }
    })
}

/// The C# name `#[net_serializable(name = "...")]` gives the type.
fn name(attributes: &[Attribute]) -> syn::Result<Option<String>> {
    let mut name = None;
    for attribute in attributes
        .iter()
        .filter(|attribute| attribute.path().is_ident("net_serializable"))
    {
        attribute.parse_nested_meta(|meta| {
            if !meta.path.is_ident("name") {
                return Err(meta.error("expected `name = \"...\"`"));
            }
            let value = meta.value()?.parse::<LitStr>()?;
            if value.value().is_empty() {
                return Err(syn::Error::new_spanned(
                    value,
                    "the C# name cannot be empty",
                ));
            }
            name = Some(value.value());
            Ok(())
        })?;
    }
    Ok(name)
}

#[cfg(test)]
#[path = "tests/net_serializable.rs"]
mod tests;
