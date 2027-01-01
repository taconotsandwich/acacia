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
    let mode = wire_mode(&input.attrs)?;
    if mode == WireMode::Payload {
        return message(&input);
    }
    if !input.generics.params.is_empty() || input.generics.where_clause.is_some() {
        return Err(syn::Error::new_spanned(
            &input.generics,
            "NetWire types cannot be generic",
        ));
    }
    let flags = mode == WireMode::Flags;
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
    // The static that holds the shape cannot name `Self`, so field types
    // name the struct instead.
    let types = fields
        .iter()
        .map(|(_, _, ty)| syn::parse2::<syn::Type>(name_self(quote!(#ty), ident)))
        .collect::<syn::Result<Vec<_>>>()?;
    let shapes = fields
        .iter()
        .zip(&types)
        .map(|((_, name, _), ty)| quote!((#name, <#ty as #NET::RpcWire>::shape)));
    let members = fields
        .iter()
        .map(|(name, _, _)| syn::Member::Named(name.clone()))
        .collect::<Vec<_>>();
    let implementation = struct_codec(
        quote! {
            impl #NET::SealedNetWire for #ident {}

            impl #NET::NetWire for #ident
        },
        &members,
        quote!(writer_with_struct),
        quote!(reader_with_struct),
        quote!(&__SHAPE),
    );
    Ok(quote! {
        const _: () = {
            static __SHAPE: #NET::WireStruct = #NET::WireStruct::new(
                concat!(module_path!(), "::", stringify!(#ident)),
                &[#(#shapes),*],
            );

            impl #NET::RpcWire for #ident {
                fn shape() -> #NET::WireShape {
                    #NET::WireShape::Struct(&__SHAPE)
                }
            }

            impl #NET::VecElement for #ident {}
            impl #NET::OptionElement for #ident {}

            #implementation
        };
    })
}

fn struct_codec(
    header: TokenStream,
    members: &[syn::Member],
    write_guard: TokenStream,
    read_guard: TokenStream,
    scope: TokenStream,
) -> TokenStream {
    let net = NET;
    quote! {
        #header {
            fn encode(&self, w: &mut #net::NetWriter<'_>) -> ::core::result::Result<(), #net::NetError> {
                #net::#write_guard(w, #scope, |w| {
                    #(#net::NetWire::encode(&self.#members, w)?;)*
                    ::core::result::Result::Ok(())
                })
            }
            fn decode(r: &mut #net::NetReader<'_>) -> ::core::result::Result<Self, #net::NetError> {
                #net::#read_guard(r, #scope, |r| {
                    ::core::result::Result::Ok(Self { #(#members: #net::NetWire::decode(r)?,)* })
                })
            }
        }
    }
}

/// A message has an identity of its own and needs no RPC signature.
pub fn message(input: &DeriveInput) -> syn::Result<TokenStream> {
    let ident = &input.ident;
    let mut generics = input.generics.clone();
    for param in generics.type_params_mut() {
        param.bounds.push(syn::parse_quote!(#NET::NetWire));
    }
    let (params, args, constraints) = generics.split_for_impl();
    let header = quote! {
        impl #params #NET::SealedNetWire for #ident #args #constraints {}

        impl #params #NET::NetWire for #ident #args #constraints
    };
    match &input.data {
        Data::Struct(data) => {
            let members = data.fields.members().collect::<Vec<_>>();
            Ok(struct_codec(
                header,
                &members,
                quote!(writer_with_depth),
                quote!(reader_with_depth),
                quote!(::core::any::type_name::<Self>()),
            ))
        }
        Data::Enum(data) => {
            let net = NET;
            let mut encode = Vec::new();
            let mut decode = Vec::new();
            for (index, variant) in data.variants.iter().enumerate() {
                let tag = index as u32;
                let name = &variant.ident;
                let fields = variant.fields.members().collect::<Vec<_>>();
                let locals: Vec<_> = (0..fields.len()).map(|n| quote::format_ident!("__field{n}")).collect();
                encode.push(quote! {
                    Self::#name { #(#fields: #locals,)* } => {
                        w.write_u32(#tag);
                        #(#net::NetWire::encode(#locals, w)?;)*
                    }
                });
                decode.push(quote! {
                    #tag => Self::#name { #(#fields: #net::NetWire::decode(r)?,)* },
                });
            }
            Ok(quote! {
                #header {
                    fn encode(&self, w: &mut #NET::NetWriter<'_>)
                        -> ::core::result::Result<(), #NET::NetError> {
                        #NET::writer_with_depth(w, ::core::any::type_name::<Self>(), |w| {
                            match self { #(#encode)* }
                            ::core::result::Result::Ok(())
                        })
                    }
                    fn decode(r: &mut #NET::NetReader<'_>) -> ::core::result::Result<Self, #NET::NetError> {
                        #NET::reader_with_depth(r, ::core::any::type_name::<Self>(), |r| {
                            ::core::result::Result::Ok(match r.read_u32()? {
                                #(#decode)*
                                _ => return ::core::result::Result::Err(
                                    #NET::wire_decode_error("unknown message variant"),
                                ),
                            })
                        })
                    }
                }
            })
        }
        Data::Union(_) => Err(syn::Error::new_spanned(ident, "messages cannot be unions")),
    }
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
            impl #NET::NetFlags for #ident {
                const SIGNATURE: &'static str = #signature;
                const MASK: u32 = #mask;
                const NAME: &'static str = #name;
                const MEMBERS: &'static [Self] = &[#(Self::#variants),*];
                fn bits(self) -> u32 {
                    match self { #(Self::#variants => #values,)* }
                }
            }

            impl ::core::ops::BitOr for #ident {
                type Output = #NET::Flags<#ident>;
                fn bitor(self, other: Self) -> Self::Output {
                    #NET::Flags::from(self) | other
                }
            }
        };
    }
    let undefined = format!("received undefined value {{}} for enum '{ident}'");
    quote! {
        impl #NET::RpcWire for #ident {
            fn shape() -> #NET::WireShape {
                #NET::WireShape::Text(#signature)
            }
        }

        impl #NET::VecElement for #ident {}

        impl #NET::OptionElement for #ident {}

        impl #NET::SealedNetWire for #ident {}

        impl #NET::NetWire for #ident {
            fn encode(&self, w: &mut #NET::NetWriter<'_>) -> ::core::result::Result<(), #NET::NetError> {
                w.write_u32(match self { #(Self::#variants => #values,)* });
                ::core::result::Result::Ok(())
            }
            fn decode(r: &mut #NET::NetReader<'_>) -> ::core::result::Result<Self, #NET::NetError> {
                match r.read_u32()? {
                    #(#values => ::core::result::Result::Ok(Self::#variants),)*
                    __raw => ::core::result::Result::Err(
                        #NET::wire_decode_error(format_args!(#undefined, __raw)),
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

#[derive(PartialEq, Eq)]
enum WireMode {
    Rpc,
    Flags,
    Payload,
}

fn wire_mode(attributes: &[Attribute]) -> syn::Result<WireMode> {
    let mut mode = WireMode::Rpc;
    for attribute in attributes.iter().filter(|a| a.path().is_ident("net_wire")) {
        attribute.parse_nested_meta(|meta| {
            if mode != WireMode::Rpc {
                return Err(meta.error("choose a single wire layout"));
            }
            mode = if meta.path.is_ident("flags") {
                WireMode::Flags
            } else if meta.path.is_ident("payload") {
                WireMode::Payload
            } else {
                return Err(meta.error("expected `flags` or `payload`"));
            };
            Ok(())
        })?;
    }
    Ok(mode)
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
