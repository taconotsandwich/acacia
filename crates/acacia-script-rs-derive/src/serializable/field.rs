//! Script-field support for `#[serializable]` types: a struct becomes a `Table` field
//! whose members are authored as a nested table or as dotted keys, and a unit enum
//! becomes an `Enum` field authored by member name.
//!
//! A struct's impls carry one bound per member type, written as a higher-ranked bound so
//! that a member type with no field support makes the impls not apply rather than fail
//! to compile: such a struct still has its value-tree codec, it just cannot be a
//! `#[field]`. A struct with a `#[via_serde]` member gets no field support at all.

use proc_macro2::TokenStream;
use quote::quote;

use super::StoredField;
use crate::paths::SCRIPT_API;

fn private() -> TokenStream {
    quote!(#SCRIPT_API)
}

/// `FieldValue`, `FieldElement` and `FieldTable` for a struct, members in declaration
/// order.
pub(super) fn object(ident: &syn::Ident, fields: &[StoredField]) -> TokenStream {
    if fields.iter().any(|field| field.via_serde) {
        return TokenStream::new();
    }
    let private = private();
    let tree = super::tree();
    let mut declared: Vec<&StoredField> = fields.iter().collect();
    declared.sort_by_key(|field| field.order);
    let idents: Vec<&syn::Ident> = declared.iter().map(|field| &field.ident).collect();
    let keys: Vec<&String> = declared.iter().map(|field| &field.key).collect();
    let types: Vec<&syn::Type> = declared.iter().map(|field| &field.ty).collect();
    let former: Vec<TokenStream> = declared
        .iter()
        .map(|field| {
            let names = &field.former_names;
            quote!(&[#(#names),*])
        })
        .collect();
    let none = quote!(#private::ReplicationPolicy::NONE);
    let children = keys
        .iter()
        .zip(&types)
        .zip(&former)
        .map(|((key, ty), former)| crate::emit::field_meta(key, ty, &none, &quote!(&[]), former));
    let bounds = quote! {
        where #(for<'__acacia_field> #types: #private::FieldValue,)*
    };
    quote! {
        const _: () = {
            impl #private::FieldValue for #ident #bounds {
                const KIND: #private::FieldKind = #private::FieldKind::Table;
                const CHILDREN: &'static [#private::FieldMeta] = &[#(#children),*];

                fn read_authored(
                    __acacia_fields: &#private::AuthoredScriptFields,
                    __acacia_key: &::core::primitive::str,
                ) -> ::core::result::Result<
                    ::core::option::Option<Self>,
                    #private::AuthoredFieldError,
                > {
                    #private::read_table::<Self>(__acacia_fields, __acacia_key)
                }

                fn read_authored_into(
                    &mut self,
                    __acacia_fields: &#private::AuthoredScriptFields,
                    __acacia_key: &::core::primitive::str,
                    __acacia_former: &[&::core::primitive::str],
                ) -> ::core::result::Result<(), #private::AuthoredFieldError> {
                    #private::read_table_into(self, __acacia_fields, __acacia_key, __acacia_former)
                }

                fn to_authored(&self) -> #tree::Value {
                    #private::table_to_authored(self)
                }
            }

            impl #private::FieldElement for #ident #bounds {
                fn read_authored_list(
                    __acacia_fields: &#private::AuthoredScriptFields,
                    __acacia_key: &::core::primitive::str,
                ) -> ::core::result::Result<
                    ::core::option::Option<#private::Vec<Self>>,
                    #private::AuthoredFieldError,
                > {
                    #private::read_table_list::<Self>(__acacia_fields, __acacia_key)
                }
            }

            impl #private::FieldTable for #ident #bounds {
                const TYPE_NAME: &'static ::core::primitive::str =
                    <Self as #tree::TreeObject>::SIMPLE_NAME;

                fn read_members(
                    &mut self,
                    __acacia_members: &#private::AuthoredScriptFields,
                ) -> ::core::result::Result<(), #private::AuthoredFieldError> {
                    #(
                        <#types as #private::FieldValue>::read_authored_into(
                            &mut self.#idents,
                            __acacia_members,
                            #keys,
                            #former,
                        )?;
                    )*
                    ::core::result::Result::Ok(())
                }

                fn write_members(&self) -> #tree::Table {
                    #[allow(unused_mut)]
                    let mut __acacia_table = #tree::Table::new();
                    #(
                        __acacia_table.insert(
                            #private::String::from(#keys),
                            <#types as #private::FieldValue>::to_authored(&self.#idents),
                        );
                    )*
                    __acacia_table
                }
            }
        };
    }
}

/// `FieldValue` and `FieldElement` for a unit enum, variants in declaration order.
pub(super) fn unit_enum(ident: &syn::Ident, names: &[String]) -> TokenStream {
    let private = private();
    let tree = super::tree();
    quote! {
        const _: () = {
            impl #private::FieldValue for #ident {
                const KIND: #private::FieldKind = #private::FieldKind::Enum;
                const VARIANTS: &'static [&'static ::core::primitive::str] = &[#(#names),*];

                fn read_authored(
                    __acacia_fields: &#private::AuthoredScriptFields,
                    __acacia_key: &::core::primitive::str,
                ) -> ::core::result::Result<
                    ::core::option::Option<Self>,
                    #private::AuthoredFieldError,
                > {
                    #private::read_enum_field::<Self>(__acacia_fields, __acacia_key)
                }

                fn to_authored(&self) -> #tree::Value {
                    #private::enum_to_authored(self)
                }
            }

            impl #private::FieldElement for #ident {
                fn read_authored_list(
                    __acacia_fields: &#private::AuthoredScriptFields,
                    __acacia_key: &::core::primitive::str,
                ) -> ::core::result::Result<
                    ::core::option::Option<#private::Vec<Self>>,
                    #private::AuthoredFieldError,
                > {
                    #private::read_enum_list::<Self>(__acacia_fields, __acacia_key)
                }
            }
        };
    }
}
