//! Emitters for authored `#[field]` members, shared by `#[script]` and
//! `#[data]`: deserialization, capture, bound probes, metadata and defaults.

use proc_macro2::TokenStream;
use quote::quote;

use crate::parse::{FieldAttr, FieldSpec};

/// Split authored fields into the parallel lists consumed by all shared field
/// emitters.
pub(super) fn field_parts(
    fields: &[FieldSpec],
) -> (Vec<&syn::Ident>, Vec<String>, Vec<&syn::Type>) {
    let idents = fields.iter().map(|field| &field.ident).collect();
    let keys = fields.iter().map(|field| field.ident.to_string()).collect();
    let types = fields.iter().map(|field| &field.ty).collect();
    (idents, keys, types)
}

/// The key each authored field is read from: its own name, or for a field with
/// `formerly_named` keys the first of its own and its former keys that was
/// authored, so its own key wins when both are.
pub(super) fn read_keys(fields: &[FieldSpec]) -> Vec<TokenStream> {
    fields
        .iter()
        .map(|field| {
            let key = field.ident.to_string();
            if field.former_names.is_empty() {
                return quote!(#key);
            }
            let former = &field.former_names;
            quote!(__acacia_fields.stored_key(#key, &[ #(#former),* ]))
        })
        .collect()
}

/// Emit the authored-`#[field]` deserializer shared by script and data types.
/// Members without `#[field]` keep their `Default`; an empty field list emits a
/// no-op body.
pub(super) fn deserialize_fields(
    ident: &syn::Ident,
    field_idents: &[&syn::Ident],
    field_keys: &[TokenStream],
    field_types: &[&syn::Type],
) -> TokenStream {
    quote! {
        impl ::acacia_script_rs::__private::DeserializeFields for #ident {
            fn acacia_deserialize_fields(
                &mut self,
                __acacia_fields: &::acacia_script_rs::__private::AuthoredScriptFields,
            ) -> ::core::result::Result<(), ::acacia_script_rs::__private::AuthoredFieldError> {
                #(
                    if let ::core::option::Option::Some(__acacia_value) =
                        <#field_types as ::acacia_script_rs::__private::FieldValue>::read_authored(
                            __acacia_fields,
                            #field_keys,
                        )?
                    {
                        self.#field_idents = __acacia_value;
                    }
                )*
                ::core::result::Result::Ok(())
            }
        }
    }
}

pub(super) fn capture_fields(
    ident: &syn::Ident,
    field_idents: &[&syn::Ident],
    field_keys: &[String],
    field_types: &[&syn::Type],
) -> TokenStream {
    quote! {
        impl ::acacia_script_rs::__private::CaptureScriptFields for #ident {
            fn acacia_capture_fields(&self) -> ::acacia_script_rs::__private::ScriptFieldValues {
                let mut __acacia_fields = ::acacia_script_rs::__private::Vec::new();
                #(
                    __acacia_fields.push((
                        ::acacia_script_rs::__private::String::from(#field_keys),
                        <#field_types as ::acacia_script_rs::__private::FieldValue>::to_authored(
                            &self.#field_idents,
                        ),
                    ));
                )*
                __acacia_fields
            }
        }
    }
}

/// Emit the concrete type and authored-field bound probes. Scripts additionally
/// require `Clone` for their ECS blob-column clone thunk; data types omit that
/// probe because their records carry no clone thunk.
pub(super) fn bound_assertions(
    ident: &syn::Ident,
    field_types: &[&syn::Type],
    require_clone: bool,
) -> TokenStream {
    let clone_declaration = require_clone.then(|| {
        quote! { fn __assert_clone<T: ::core::clone::Clone>() {} }
    });
    let clone_call = require_clone.then(|| quote! { __assert_clone::<#ident>(); });

    quote! {
        const _: fn() = || {
            fn __assert_default<T: ::core::default::Default>() {}
            #clone_declaration
            fn __assert_send<T: ::core::marker::Send>() {}
            fn __assert_sync<T: ::core::marker::Sync>() {}
            fn __assert_static<T: 'static>() {}
            fn __assert_field<T: ::acacia_script_rs::__private::FieldValue>() {}
            __assert_default::<#ident>();
            #clone_call
            __assert_send::<#ident>();
            __assert_sync::<#ident>();
            __assert_static::<#ident>();
            #( __assert_field::<#field_types>(); )*
        };
    }
}

/// Emit one `FieldMeta` per authored field, in declaration order. The metadata
/// uses the field type's element kind and independent list flag, and carries
/// the field's `#[field(..)]` inspector arguments in the order written and its
/// former keys.
pub(super) fn field_metadata(
    field_keys: &[String],
    field_types: &[&syn::Type],
    field_count: usize,
    fields: &[FieldSpec],
) -> TokenStream {
    let policies = fields.iter().map(|field| {
        if field.replicated {
            let predict = field.predict;
            let interpolate = field.interpolate;
            quote!(::acacia_script_rs::__private::ReplicationPolicy::replicated(#predict, #interpolate))
        } else {
            quote!(::acacia_script_rs::__private::ReplicationPolicy::NONE)
        }
    });
    let attributes = fields.iter().map(|field| {
        let attributes = field.attributes.iter().map(field_attribute);
        quote!(&[ #(#attributes),* ])
    });
    let former_names = fields.iter().map(|field| {
        let former = &field.former_names;
        quote!(&[ #(#former),* ])
    });
    quote! {
        static __ACACIA_FIELDS:
            [::acacia_script_rs::__private::FieldMeta; #field_count] = [
            #(
                ::acacia_script_rs::__private::field_meta(
                    #field_keys,
                    <#field_types as ::acacia_script_rs::__private::FieldValue>::KIND,
                    <#field_types as ::acacia_script_rs::__private::FieldValue>::IS_LIST,
                    <#field_types as ::acacia_script_rs::__private::FieldValue>::ASSET_TYPE,
                    #policies,
                    #attributes,
                    #former_names,
                )
            ),*
        ];
    }
}

/// The `FieldAttribute` constant one `#[field(..)]` argument records.
fn field_attribute(attribute: &FieldAttr) -> TokenStream {
    let path = quote!(::acacia_script_rs::__private::FieldAttribute);
    match attribute {
        FieldAttr::Name(name) => quote!(#path::Name(#name)),
        FieldAttr::Order(order) => quote!(#path::Order(#order)),
        FieldAttr::Tooltip(text) => quote!(#path::Tooltip(#text)),
        FieldAttr::Range { min, max } => {
            let (min, max) = (float(*min), float(*max));
            quote!(#path::Range { min: #min, max: #max })
        }
        FieldAttr::Group(label) => quote!(#path::Group(#label)),
        FieldAttr::EndGroup => quote!(#path::EndGroup),
        FieldAttr::Hide => quote!(#path::Hide),
        FieldAttr::FilePath(filter) => {
            let filter = filter.as_ref().map_or_else(String::new, syn::LitStr::value);
            quote!(#path::FilePath(#filter))
        }
        FieldAttr::FolderPath => quote!(#path::FolderPath),
        FieldAttr::Bitmask(names) => quote!(#path::Bitmask(&[ #(#names),* ])),
        FieldAttr::Inspector(inspector) => crate::inspector_attribute::field_attribute(inspector),
    }
}

/// An `f32` as a suffixed literal, negated when the value is below zero.
fn float(value: f32) -> TokenStream {
    let literal = proc_macro2::Literal::f32_suffixed(value.abs());
    if value.is_sign_negative() {
        quote!(-#literal)
    } else {
        quote!(#literal)
    }
}

/// Build the field-defaults blob statements for the builder: render
/// `T::default()`, encode each `#[field]`'s value through its `FieldValue`
/// inverse, and leak the encoded bytes into the record (the manifest is `'static`
/// and built once). A field-less script emits nothing and the record's slice
/// stays empty.
pub(super) fn field_defaults(
    field_keys: &[String],
    field_idents: &[&syn::Ident],
    field_types: &[&syn::Type],
    ident: &syn::Ident,
) -> TokenStream {
    if field_keys.is_empty() {
        return quote!();
    }
    quote! {
        let __acacia_d = <#ident as ::core::default::Default>::default();
        let mut __acacia_entries = ::acacia_script_rs::__private::Vec::new();
        #(
            __acacia_entries.push((
                ::acacia_script_rs::__private::String::from(#field_keys),
                <#field_types as ::acacia_script_rs::__private::FieldValue>::to_authored(
                    &__acacia_d.#field_idents,
                ),
            ));
        )*
        let __acacia_defaults =
            ::acacia_script_rs::__private::leak_field_defaults(__acacia_entries);
        __acacia_record.field_defaults = __acacia_defaults;
    }
}
