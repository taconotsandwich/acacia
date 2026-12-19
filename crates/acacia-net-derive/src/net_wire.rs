//! `#[derive(NetWire)]`: a struct or fieldless enum an RPC can exchange with
//! a C# peer. The derive writes the type's NetWire impl, so the bytes match
//! the C# codec, and its RPC signature, so both peers name the same layout.
//!
//! A struct encodes as its fields in declaration order and names itself
//! `struct<Name:type,...>`, each field under its C# name: the Rust name in
//! PascalCase, or `#[net_wire(name = "...")]`. Its shape is one static that
//! names each field's shape by the function that builds it, so structs may
//! hold themselves or each other through a `Vec`; a struct that reaches
//! itself counts its levels and stops past `MAX_RECURSION_DEPTH`. A field
//! type C# cannot name, a `Box` among them, fails its `NetWire` bound, so
//! a struct cannot hold itself any other way. An enum encodes
//! as the varint u32 of its value and names itself `enum<Name=value,...>`,
//! sorted by value. With
//! `#[net_wire(flags)]` the enum is a C# `[Flags]` enum instead: it
//! implements `NetFlags`, names itself `flags<Name=value,...>`, and an RPC
//! sends a combination of its members as `Flags<Self>`.

use crate::paths::NET;
use proc_macro2::{Group, TokenStream, TokenTree};
use quote::quote;
use syn::{Attribute, Data, DeriveInput, Expr, ExprLit, Fields, Ident, Lit, LitStr};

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
                            lit: Lit::Int(value), ..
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

fn expand_struct(ident: &Ident, fields: &[(Ident, String, &syn::Type)]) -> syn::Result<TokenStream> {
    let wire = quote!(#NET::core::wire);
    // The static that holds the shape cannot name `Self`, so field types
    // name the struct instead.
    let types = fields
        .iter()
        .map(|(_, _, ty)| syn::parse2::<syn::Type>(name_self(quote!(#ty), ident)))
        .collect::<syn::Result<Vec<_>>>()?;
    let shapes = fields
        .iter()
        .zip(&types)
        .map(|((_, name, _), ty)| quote!((#name, <#ty as #wire::RpcWire>::shape)));
    let names: Vec<_> = fields.iter().map(|(name, _, _)| name).collect();
    let codec = quote!(#NET::core::net_serializable);
    Ok(quote! {
        const _: () = {
            static __SHAPE: #wire::WireStruct = #wire::WireStruct::new(
                concat!(module_path!(), "::", stringify!(#ident)),
                &[#(#shapes),*],
            );

            impl #wire::RpcWire for #ident {
                fn shape() -> #wire::WireShape {
                    #wire::WireShape::Struct(&__SHAPE)
                }
            }

            impl #wire::VecElement for #ident {}
            impl #wire::OptionElement for #ident {}

            impl #wire::NetWire for #ident {
                fn encode(&self, w: &mut #codec::NetWriter<'_>) -> ::core::result::Result<(), #codec::NetCodecError> {
                    w.with_struct(&__SHAPE, |w| {
                        #(#wire::NetWire::encode(&self.#names, w)?;)*
                        ::core::result::Result::Ok(())
                    })
                }
                fn decode(r: &mut #codec::NetReader<'_>) -> ::core::result::Result<Self, #codec::NetCodecError> {
                    r.with_struct(&__SHAPE, |r| {
                        ::core::result::Result::Ok(Self { #(#names: #wire::NetWire::decode(r)?,)* })
                    })
                }
            }
        };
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
            impl #NET::core::wire::NetFlags for #ident {
                const SIGNATURE: &'static str = #signature;
                const MASK: u32 = #mask;
                const NAME: &'static str = #name;
                const MEMBERS: &'static [Self] = &[#(Self::#variants),*];
                fn bits(self) -> u32 {
                    match self { #(Self::#variants => #values,)* }
                }
            }

            impl ::core::ops::BitOr for #ident {
                type Output = #NET::core::wire::Flags<#ident>;
                fn bitor(self, other: Self) -> Self::Output {
                    #NET::core::wire::Flags::from(self) | other
                }
            }
        };
    }
    let codec = quote!(#NET::core::net_serializable);
    let undefined = format!("received undefined value {{}} for enum '{ident}'");
    quote! {
        impl #NET::core::wire::RpcWire for #ident {
            fn shape() -> #NET::core::wire::WireShape {
                #NET::core::wire::WireShape::Text(#signature)
            }
        }

        impl #NET::core::wire::VecElement for #ident {}

        impl #NET::core::wire::OptionElement for #ident {}

        impl #NET::core::wire::NetWire for #ident {
            fn encode(&self,w:&mut #codec::NetWriter<'_>)->::core::result::Result<(),#codec::NetCodecError>{
                w.write_u32(match self { #(Self::#variants => #values,)* });
                ::core::result::Result::Ok(())
            }
            fn decode(r:&mut #codec::NetReader<'_>)->::core::result::Result<Self,#codec::NetCodecError>{
                match r.read_u32()? {
                    #(#values => ::core::result::Result::Ok(Self::#variants),)*
                    __raw => ::core::result::Result::Err(
                        #codec::NetCodecError::new(format_args!(#undefined, __raw)),
                    ),
                }
            }
        }
    }
}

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
