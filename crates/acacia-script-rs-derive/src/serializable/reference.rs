//! `#[serializable(reference)]`: a reference contract, the managed `[Reference]` interface or
//! base class, as an enum with one variant per implementation. A `Shared` field holds it;
//! each variant's object writes its own fields under its own `$type`.
//!
//! The managed generator checks the implementations a data asset reaches: distinct short
//! names (ACASER002), old short names that name one implementation (ACASER003) and no
//! field the `type` key would hide (ACASER004). The derive cannot see which contracts a data
//! asset reaches, so it checks every contract, as constants evaluated while it compiles.

use proc_macro2::TokenStream;
use quote::{quote, quote_spanned};
use syn::spanned::Spanned;

use super::args::{Implementation, Serializable};
use super::shape::written;
use super::{canonical_name, tree};

pub(super) fn contract(input: &Serializable, implementations: &[Implementation]) -> TokenStream {
    let tree = tree();
    let item = &input.item;
    let ident = &input.ident;
    let name = canonical_name(input);
    let variants: Vec<&syn::Ident> = implementations.iter().map(|each| &each.ident).collect();
    let types: Vec<&syn::Type> = implementations.iter().map(|each| &each.ty).collect();
    let indices = 0..implementations.len();
    let (created, last) = creations(implementations);
    let checks = checks(input, implementations);
    quote! {
        #item

        const _: () = {
            impl #tree::TreeReference for #ident {
                const CONTRACT: &'static ::core::primitive::str = #name;
                const IMPLEMENTATIONS: &'static [#tree::Implementation] =
                    &[#(#tree::Implementation::of::<#types>()),*];

                fn implementation(&self) -> ::core::primitive::usize {
                    match self {
                        #(Self::#variants(_) => #indices,)*
                    }
                }

                fn create(index: ::core::primitive::usize) -> Self {
                    match index {
                        #(#created)*
                        _ => #last,
                    }
                }

                fn write_fields(
                    &mut self,
                    __acacia_writer: &mut #tree::TreeWriter,
                ) -> ::core::result::Result<#tree::Table, #tree::TreeError> {
                    match self {
                        #(Self::#variants(__acacia_value) => {
                            <#types as #tree::TreeObject>::write_fields(__acacia_value, __acacia_writer)
                        })*
                    }
                }

                fn read_fields<'__acacia>(
                    &mut self,
                    __acacia_reader: &mut #tree::TreeReader<'__acacia>,
                    __acacia_table: &'__acacia #tree::Table,
                    __acacia_reserved: ::core::primitive::usize,
                ) -> ::core::result::Result<(), #tree::TreeError> {
                    match self {
                        #(Self::#variants(__acacia_value) => {
                            <#types as #tree::TreeObject>::read_fields(
                                __acacia_value,
                                __acacia_reader,
                                __acacia_table,
                                __acacia_reserved,
                            )
                        })*
                    }
                }
            }

            #(#checks)*
        };
    }
}

/// The `create` arms: every implementation but the last by index, and the last as the
/// fallback arm.
fn creations(implementations: &[Implementation]) -> (Vec<TokenStream>, TokenStream) {
    let default = |each: &Implementation| {
        let (variant, ty) = (&each.ident, &each.ty);
        quote!(Self::#variant(<#ty as ::core::default::Default>::default()))
    };
    let (last, rest) = implementations
        .split_last()
        .map_or((TokenStream::new(), &[][..]), |(last, rest)| {
            (default(last), rest)
        });
    let arms = rest
        .iter()
        .enumerate()
        .map(|(index, each)| {
            let created = default(each);
            quote!(#index => #created,)
        })
        .collect();
    (arms, last)
}

/// The constant assertions of the managed data-asset rules, each at the implementation it
/// names.
fn checks(input: &Serializable, implementations: &[Implementation]) -> Vec<TokenStream> {
    let tree = tree();
    let ident = &input.ident;
    let owner = ident.to_string();
    let mut checks = Vec::new();
    for (index, each) in implementations.iter().enumerate() {
        let ty = &each.ty;
        let shown = literal(&written(ty));
        for earlier in &implementations[..index] {
            let other = &earlier.ty;
            let message = format!(
                "ACASER002: '[Reference]' base '{owner}' has two implementations with one \
                 short name: '{}' and '{shown}'",
                literal(&written(other))
            );
            checks.push(quote_spanned! {ty.span()=>
                const _: () = ::core::assert!(
                    !#tree::__private::same_name(
                        <#other as #tree::TreeObject>::SIMPLE_NAME,
                        <#ty as #tree::TreeObject>::SIMPLE_NAME,
                    ),
                    #message,
                );
            });
        }
        let message = format!(
            "ACASER003: a `formerly_named` name of '{shown}' is already used by another \
             implementation of '{owner}'"
        );
        checks.push(quote_spanned! {ty.span()=>
            const _: () = ::core::assert!(
                !#tree::__private::former_name_in_use(
                    <#ident as #tree::TreeReference>::IMPLEMENTATIONS,
                    #index,
                ),
                #message,
            );
        });
        let message = format!(
            "ACASER004: 'type' is a reserved key in data assets; '[Reference]' implementations \
             cannot have a field named 'type', and '{shown}' has one"
        );
        checks.push(quote_spanned! {ty.span()=>
            const _: () = ::core::assert!(
                !#tree::__private::stores_key(
                    <#ty as #tree::TreeObject>::KEYS,
                    #tree::DATA_TYPE_KEY,
                ),
                #message,
            );
        });
    }
    checks
}

/// Text that reads as itself in a panic message, which formats braces.
fn literal(text: &str) -> String {
    text.replace('{', "{{").replace('}', "}}")
}
