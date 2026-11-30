//! Emitters for authored `#[field]` members, shared by `#[script]` and
//! `#[data]`: deserialization, capture, bound probes, metadata and defaults.

use proc_macro2::TokenStream;
use quote::quote;

use crate::parse::{FieldAttr, FieldSpec};

/// Split authored fields into the parallel lists consumed by all shared field
/// emitters.
pub(super) fn field_parts(fields: &[FieldSpec]) -> (Vec<&syn::Ident>, Vec<String>, Vec<&syn::Type>) {
    let idents = fields.iter().map(|field| &field.ident).collect();
    let keys = fields.iter().map(|field| field.ident.to_string()).collect();
    let types = fields.iter().map(|field| &field.ty).collect();
    (idents, keys, types)
}

/// Emit the authored-`#[field]` deserializer shared by script and data types.
/// Each field overlays the value authored under its own key or, when that was
/// not authored, under the first of its former keys that was. Members without
/// `#[field]` keep their `Default`; an empty field list emits a no-op body.
pub(super) fn deserialize_fields(ident: &syn::Ident, fields: &[FieldSpec]) -> TokenStream {
    let (field_idents, field_keys, field_types) = field_parts(fields);
    let former_names = fields.iter().map(|field| {
        let former = &field.former_names;
        quote!(&[ #(#former),* ])
    });
    quote! {
        impl ::acacia_script_rs::__private::DeserializeFields for #ident {
            fn acacia_deserialize_fields(
                &mut self,
                __acacia_fields: &::acacia_script_rs::__private::AuthoredScriptFields,
            ) -> ::core::result::Result<(), ::acacia_script_rs::__private::AuthoredFieldError> {
                #(
                    <#field_types as ::acacia_script_rs::__private::FieldValue>::read_authored_into(
                        &mut self.#field_idents,
                        __acacia_fields,
                        #field_keys,
                        #former_names,
                    )?;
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
pub(super) fn bound_assertions(ident: &syn::Ident, field_types: &[&syn::Type], require_clone: bool) -> TokenStream {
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
/// takes the kind, container, asset target, struct members and enum variants
/// from the field type, and carries the field's `#[field(..)]` inspector
/// arguments in the order written and its former keys.
pub(super) fn field_metadata(
    field_keys: &[String],
    field_types: &[&syn::Type],
    field_count: usize,
    fields: &[FieldSpec],
) -> TokenStream {
    let metas = fields
        .iter()
        .zip(field_keys)
        .zip(field_types)
        .map(|((field, key), ty)| {
            let policy = if field.replicated {
                let predict = field.predict;
                let interpolate = field.interpolate;
                quote!(::acacia_script_rs::__private::ReplicationPolicy::replicated(#predict, #interpolate))
            } else {
                quote!(::acacia_script_rs::__private::ReplicationPolicy::NONE)
            };
            let attributes = field.attributes.iter().map(field_attribute);
            let former = &field.former_names;
            field_meta(
                key,
                ty,
                &policy,
                &quote!(&[ #(#attributes),* ]),
                &quote!(&[ #(#former),* ]),
            )
        });
    quote! {
        static __ACACIA_FIELDS:
            [::acacia_script_rs::__private::FieldMeta; #field_count] = [#(#metas),*];
    }
}

/// The `FieldMeta` literal of one field of type `ty` under `key`. The kind,
/// container, asset target, struct members and enum variants are the type's
/// `FieldValue` constants, read in place so an unsupported type reports only
/// its `FieldValue` error.
pub(crate) fn field_meta(
    key: &str,
    ty: &syn::Type,
    policy: &TokenStream,
    attributes: &TokenStream,
    former_names: &TokenStream,
) -> TokenStream {
    let private = quote!(::acacia_script_rs::__private);
    let value = quote!(<#ty as #private::FieldValue>);
    quote! {
        #private::FieldMeta {
            replication: #policy,
            name: #key,
            asset_type: #value::ASSET_TYPE,
            kind: #value::KIND,
            container: #value::CONTAINER,
            attributes: #attributes,
            former_names: #former_names,
            children: #value::CHILDREN,
            variants: #value::VARIANTS,
        }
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
