//! `#[derive(NetWire)]`: a struct or fieldless enum an RPC can exchange with
//! a C# peer. The derive writes the type's serde impls, so the bytes match
//! the C# codec, and its RPC signature, so both peers name the same layout.
//!
//! A struct encodes as its fields in declaration order and names itself
//! `struct<Name:type,...>`, each field under its C# name: the Rust name in
//! PascalCase, or `#[net_wire(name = "...")]`. Its shape holds its fields'
//! shapes one level down, so structs may hold themselves or each other
//! through a `Vec` or `Option`; a struct that reaches itself counts its levels
//! and stops past `MAX_RECURSION_DEPTH`. An enum encodes as the varint u32 of its
//! value and names itself `enum<Name=value,...>`, sorted by value. With
//! `#[net_wire(flags)]` the enum is a C# `[Flags]` enum instead: it
//! implements `NetFlags`, names itself `flags<Name=value,...>`, and an RPC
//! sends a combination of its members as `Flags<Self>`.

use proc_macro2::{Group, TokenStream, TokenTree};
use quote::{format_ident, quote};
use syn::{Attribute, Data, DeriveInput, Expr, ExprLit, Fields, Ident, Lit, LitStr};

use crate::wire_type::wire_shape;

pub fn expand(input: DeriveInput) -> syn::Result<TokenStream> {
    if !input.generics.params.is_empty() || input.generics.where_clause.is_some() {
        return Err(syn::Error::new_spanned(
            &input.generics,
            "NetWire types cannot be generic",
        ));
    }
    let flags = is_flags(&input.attrs)?;
    if flags && !matches!(input.data, Data::Enum(_)) {
        return Err(syn::Error::new_spanned(
            &input.ident,
            "only a fieldless enum can be `#[net_wire(flags)]`",
        ));
    }
    match &input.data {
        Data::Struct(data) => {
            let Fields::Named(fields) = &data.fields else {
                return Err(syn::Error::new_spanned(
                    &input.ident,
                    "NetWire structs need named fields, as C# structs have",
                ));
            };
            let fields = fields
                .named
                .iter()
                .map(|field| {
                    let ident = field.ident.clone().unwrap();
                    let name = match wire_name(&field.attrs)? {
                        Some(name) => name,
                        None => pascal_case(&ident),
                    };
                    Ok((ident, name, &field.ty))
                })
                .collect::<syn::Result<Vec<_>>>()?;
            expand_struct(&input.ident, &fields)
        }
        Data::Enum(data) => {
            if data.variants.is_empty() {
                return Err(syn::Error::new_spanned(
                    &input.ident,
                    "NetWire enums need at least one variant",
                ));
            }
            let mut members = Vec::new();
            let mut next = Some(0u32);
            for variant in &data.variants {
                if !matches!(variant.fields, Fields::Unit) {
                    return Err(syn::Error::new_spanned(
                        variant,
                        "NetWire enums cannot carry fields, as C# enums cannot",
                    ));
                }
                let value = match &variant.discriminant {
                    None => next,
                    Some((
                        _,
                        Expr::Lit(ExprLit {
                            lit: Lit::Int(value),
                            ..
                        }),
                    )) => value.base10_parse::<u32>().ok(),
                    Some(_) => None,
                };
                let Some(value) = value else {
                    return Err(syn::Error::new_spanned(
                        variant,
                        "NetWire enum values must be integer literals from 0 to 4294967295",
                    ));
                };
                next = value.checked_add(1);
                let name = match wire_name(&variant.attrs)? {
                    Some(name) => name,
                    None => variant.ident.to_string(),
                };
                members.push((variant.ident.clone(), name, value));
            }
            Ok(expand_enum(&input.ident, &members, flags))
        }
        Data::Union(_) => Err(syn::Error::new_spanned(
            &input.ident,
            "NetWire supports structs and fieldless enums",
        )),
    }
}

fn expand_struct(
    ident: &Ident,
    fields: &[(Ident, String, &syn::Type)],
) -> syn::Result<TokenStream> {
    let wire = quote!(::acacia_net::rpc::wire);
    // A struct's shape at `Up<L>` holds its fields' shapes at `L`, so it is
    // implemented level by level from just above `Floor` to `Top`, each
    // shape in a static. A const whose value points into other consts'
    // values is hashed whole by incremental compilation, which grows
    // exponentially with the levels once a struct holds two structs that
    // reach it; a pointer to a static hashes as the static's path. The
    // static cannot name `Self`, so field types name the struct instead.
    let types = fields
        .iter()
        .map(|(_, _, ty)| syn::parse2::<syn::Type>(name_self(quote!(#ty), ident)))
        .collect::<syn::Result<Vec<_>>>()?;
    let mut levels = Vec::with_capacity(STRUCT_LEVELS);
    let mut below = quote!(#wire::Floor);
    for _ in 0..STRUCT_LEVELS {
        let shapes = fields
            .iter()
            .zip(&types)
            .map(|((_, name, _), ty)| {
                let shape = wire_shape(ty, &below)?;
                Ok(quote!((#name, #shape)))
            })
            .collect::<syn::Result<Vec<_>>>()?;
        levels.push(quote! {
            impl #wire::NetWire<#wire::Up<#below>> for #ident {
                const SHAPE: &'static #wire::WireShape = {
                    static SHAPE: #wire::WireShape = #wire::WireShape::Struct(#wire::WireStruct {
                        path: concat!(module_path!(), "::", stringify!(#ident)),
                        fields: &[#(#shapes),*],
                    });
                    &SHAPE
                };
            }
        });
        below = quote!(#wire::Up<#below>);
    }
    let serde = quote!(#wire::__serde);
    let guard = |error: TokenStream| {
        quote! {
            let __guard = #wire::RecursionGuard::enter_struct::<Self>(
                concat!(module_path!(), "::", stringify!(#ident)),
            )
            .map_err(<#error>::custom)?;
        }
    };
    let serialize_guard = guard(quote!(__S::Error as #serde::ser::Error));
    let deserialize_guard = guard(quote!(__D::Error as #serde::de::Error));
    let count = fields.len();
    let names: Vec<_> = fields.iter().map(|(name, _, _)| name).collect();
    let locals: Vec<_> = (0..count)
        .map(|index| format_ident!("__field_{index}"))
        .collect();
    let indices = 0..count;
    let expecting = format!("struct {ident}");
    Ok(quote! {
        #(#levels)*

        // Names the shape once, so a layout C# could not name fails here.
        const _: bool = #wire::reaches_itself(<#ident as #wire::NetWire>::SHAPE);

        impl #serde::Serialize for #ident {
            fn serialize<__S: #serde::Serializer>(&self, serializer: __S) -> ::core::result::Result<__S::Ok, __S::Error> {
                use #serde::ser::SerializeTuple as _;
                #serialize_guard
                let mut __tuple = serializer.serialize_tuple(#count)?;
                #(__tuple.serialize_element(&self.#names)?;)*
                __tuple.end()
            }
        }

        impl<'de> #serde::Deserialize<'de> for #ident {
            fn deserialize<__D: #serde::Deserializer<'de>>(deserializer: __D) -> ::core::result::Result<Self, __D::Error> {
                struct __Visitor;
                impl<'de> #serde::de::Visitor<'de> for __Visitor {
                    type Value = #ident;
                    fn expecting(&self, formatter: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
                        formatter.write_str(#expecting)
                    }
                    fn visit_seq<__A: #serde::de::SeqAccess<'de>>(self, mut __seq: __A) -> ::core::result::Result<#ident, __A::Error> {
                        #(
                            let #locals = __seq.next_element()?.ok_or_else(|| {
                                <__A::Error as #serde::de::Error>::invalid_length(#indices, &self)
                            })?;
                        )*
                        ::core::result::Result::Ok(#ident { #(#names: #locals),* })
                    }
                }
                #deserialize_guard
                deserializer.deserialize_tuple(#count, __Visitor)
            }
        }
    })
}

fn expand_enum(ident: &Ident, members: &[(Ident, String, u32)], flags: bool) -> TokenStream {
    let mut sorted: Vec<_> = members.iter().collect();
    sorted.sort_by_key(|(_, _, value)| *value);
    let signature = format!(
        "{}<{}>",
        if flags { "flags" } else { "enum" },
        sorted
            .iter()
            .map(|(_, name, value)| format!("{name}={value}"))
            .collect::<Vec<_>>()
            .join(",")
    );
    let variants: Vec<_> = members.iter().map(|(variant, _, _)| variant).collect();
    let values: Vec<_> = members.iter().map(|(_, _, value)| value).collect();
    if flags {
        let mask = values.iter().fold(0, |mask, value| mask | **value);
        let name = ident.to_string();
        return quote! {
            impl ::acacia_net::rpc::wire::NetFlags for #ident {
                const SIGNATURE: &'static str = #signature;
                const MASK: u32 = #mask;
                const NAME: &'static str = #name;
                const MEMBERS: &'static [Self] = &[#(Self::#variants),*];
                fn bits(self) -> u32 {
                    match self { #(Self::#variants => #values,)* }
                }
            }

            impl ::core::ops::BitOr for #ident {
                type Output = ::acacia_net::rpc::wire::Flags<#ident>;
                fn bitor(self, other: Self) -> Self::Output {
                    ::acacia_net::rpc::wire::Flags::from(self) | other
                }
            }
        };
    }
    let serde = quote!(::acacia_net::rpc::wire::__serde);
    let undefined = format!("received undefined value {{}} for enum '{ident}'");
    quote! {
        impl<__L> ::acacia_net::rpc::wire::NetWire<::acacia_net::rpc::wire::Up<__L>> for #ident {
            const SHAPE: &'static ::acacia_net::rpc::wire::WireShape =
                &::acacia_net::rpc::wire::WireShape::Text(#signature);
        }

        impl #serde::Serialize for #ident {
            fn serialize<__S: #serde::Serializer>(&self, serializer: __S) -> ::core::result::Result<__S::Ok, __S::Error> {
                serializer.serialize_u32(match self { #(Self::#variants => #values,)* })
            }
        }

        impl<'de> #serde::Deserialize<'de> for #ident {
            fn deserialize<__D: #serde::Deserializer<'de>>(deserializer: __D) -> ::core::result::Result<Self, __D::Error> {
                match <u32 as #serde::Deserialize>::deserialize(deserializer)? {
                    #(#values => ::core::result::Result::Ok(Self::#variants),)*
                    __raw => ::core::result::Result::Err(
                        <__D::Error as #serde::de::Error>::custom(format_args!(#undefined, __raw)),
                    ),
                }
            }
        }
    }
}

/// How many levels `acacia_net::rpc::wire::Top` is above `Floor`: one per
/// struct that may nest, `MAX_STRUCT_NESTING`, and one more.
const STRUCT_LEVELS: usize = 33;

/// `tokens` with each `Self` replaced by `ident`.
fn name_self(tokens: TokenStream, ident: &Ident) -> TokenStream {
    tokens
        .into_iter()
        .map(|token| match token {
            TokenTree::Ident(word) if word == "Self" => TokenTree::Ident(ident.clone()),
            TokenTree::Group(group) => {
                let mut renamed = Group::new(group.delimiter(), name_self(group.stream(), ident));
                renamed.set_span(group.span());
                TokenTree::Group(renamed)
            }
            other => other,
        })
        .collect()
}

/// Whether `#[net_wire(flags)]` marks the type a C# `[Flags]` enum.
fn is_flags(attributes: &[Attribute]) -> syn::Result<bool> {
    let mut flags = false;
    for attribute in attributes
        .iter()
        .filter(|attribute| attribute.path().is_ident("net_wire"))
    {
        attribute.parse_nested_meta(|meta| {
            if meta.path.is_ident("flags") {
                flags = true;
                Ok(())
            } else {
                Err(meta.error("expected `flags`"))
            }
        })?;
    }
    Ok(flags)
}

/// The name `#[net_wire(name = "...")]` gives a field or variant.
fn wire_name(attributes: &[Attribute]) -> syn::Result<Option<String>> {
    let mut name = None;
    for attribute in attributes
        .iter()
        .filter(|attribute| attribute.path().is_ident("net_wire"))
    {
        attribute.parse_nested_meta(|meta| {
            if meta.path.is_ident("name") {
                name = Some(meta.value()?.parse::<LitStr>()?.value());
                Ok(())
            } else {
                Err(meta.error("expected `name = \"...\"`"))
            }
        })?;
    }
    Ok(name)
}

/// `max_hp` as C# names it: `MaxHp`.
fn pascal_case(ident: &Ident) -> String {
    let text = ident.to_string();
    let text = text.strip_prefix("r#").unwrap_or(&text);
    let mut name = String::with_capacity(text.len());
    let mut upper = true;
    for character in text.chars() {
        if character == '_' {
            upper = true;
        } else if upper {
            name.extend(character.to_uppercase());
            upper = false;
        } else {
            name.push(character);
        }
    }
    name
}

#[cfg(test)]
#[path = "tests/net_wire.rs"]
mod tests;
