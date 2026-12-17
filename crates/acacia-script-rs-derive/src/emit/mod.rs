//! Code generation for `#[script]` and `#[data]`.
//!
//! All generated paths go through `::acacia_script_rs::__private::*`. The record
//! is assembled by a runtime *builder* function (not a `const`) because the
//! callback slots are resolved by autoref-specialization probes, which `const`
//! evaluation cannot run; the builder is registered into a `linkme` distributed
//! slice so registration is automatic and cannot be forgotten.

mod fields;
mod record;

use proc_macro2::TokenStream;
use quote::quote;

use crate::parse::{DataInput, Presentation, ScriptInput};
use crate::serializable::{ObjectCodec, StoredField, object_codec};

pub(crate) use fields::field_meta;
use fields::{bound_assertions, capture_fields, deserialize_fields, field_defaults, field_metadata, field_parts};
use record::{access_axis, callback_slots, layout_claims};

/// Expand a `#[script]` application: the struct (unchanged, `#[field]` stripped)
/// plus a hidden `const _` block that records the type into the plugin's script
/// registry.
pub fn script(input: &ScriptInput) -> TokenStream {
    let ident = &input.ident;
    let item = &input.item;

    let name = derived_name(ident);
    let network_name = input
        .network_contract
        .as_ref()
        .map_or_else(|| name.clone(), |contract| quote!(#contract));

    // The `#[field]` members, split into the three parallel lists the generated
    // deserialize impl zips: the target idents, the authored keys (the field
    // names), and the field types (whose `FieldValue` impl reads each value).
    let (field_idents, field_keys, field_types) = field_parts(&input.fields);
    let field_count = field_idents.len();
    let deserialize_impl = deserialize_fields(ident, &input.fields);
    let capture_impl = capture_fields(ident, &field_idents, &field_keys, &field_types);
    let bound_assertions = bound_assertions(ident, &field_types, true);
    let fields_static = field_metadata(&field_keys, &field_types, field_count, &input.fields);

    let rr_names: Vec<String> = input.access.resource_reads.iter().map(|c| c.name.clone()).collect();
    let rw_names: Vec<String> = input.access.resource_writes.iter().map(|c| c.name.clone()).collect();
    let er_names: Vec<String> = input.access.event_reads.iter().map(|c| c.name.clone()).collect();

    let (cr_static, cr_expr) = access_axis("__ACACIA_CR", &input.access.component_reads);
    let (cw_static, cw_expr) = access_axis("__ACACIA_CW", &input.access.component_writes);
    let (rr_static, rr_expr) = access_axis("__ACACIA_RR", &rr_names);
    let (rw_static, rw_expr) = access_axis("__ACACIA_RW", &rw_names);
    let (er_static, er_expr) = access_axis("__ACACIA_ER", &er_names);

    let (claims_static, claims_assign) = layout_claims(input);
    let defaults_build = field_defaults(&field_keys, &field_idents, &field_types, ident);
    let execution_order = input.execution_order;
    let presentation = presentation(&input.presentation);
    let (requires_static, requires_assign) = requires(&input.requires);
    let former_names = &input.former_names;

    let (probe_traits, slots) = callback_slots(ident);

    quote! {
        #item

        // A Rust script struct *is* its ECS component (the blob column stores the
        // struct directly), so it carries the engine `Component` name seam. This
        // is what lets `ScriptCtx::get::<ThisScript>()` resolve the script's
        // host-issued component id by name - the same path engine components take.
        // The name is identical to the one the host registers the column under.
        // Every script can be disabled; the host gives its column the enable
        // track through dynamic enablement.
        impl ::acacia_script_rs::__private::Component for #ident {
            const ENABLEABLE: bool = true;

            // A script is `Clone` (its bound assertions require it), so a clone
            // copies it.
            const CLONE: ::acacia_script_rs::__private::ComponentClone<Self> =
                ::acacia_script_rs::__private::ComponentClone::copy();

            fn name() -> &'static ::core::primitive::str {
                #name
            }
        }

        impl ::acacia_script_rs::__private::EnableableComponent for #ident {}
        impl ::acacia_script_rs::__private::ScriptNetworkContract for #ident {
            const NETWORK_CONTRACT: &'static str = #network_name;
        }

        #deserialize_impl

        #capture_impl

        // All registration lives in an anonymous const so nothing leaks into the
        // enclosing module namespace.
        const _: () = {
            #bound_assertions

            const __ACACIA_SCRIPT_NAME: &::core::primitive::str = #name;

            #cr_static
            #cw_static
            #rr_static
            #rw_static
            #er_static

            #fields_static

            #claims_static

            #requires_static

            // Assemble the record at runtime: the probes below only resolve at a
            // concrete type, which `const` context cannot express - and the
            // concrete type, which `const` context cannot express.
            fn __acacia_build() -> ::acacia_script_rs::__private::ScriptRecord {
                #probe_traits
                use ::acacia_script_rs::__private::{RpcSlot as _, RpcSlotFallback as _};
                let mut __acacia_record = ::acacia_script_rs::__private::make_record::<#ident>(
                    __ACACIA_SCRIPT_NAME,
                    ::acacia_script_rs::__private::field_deserialize_thunk::<#ident>,
                    [ #slots ],
                    [ #cr_expr, #cw_expr, #rr_expr, #rw_expr, #er_expr ],
                    &__ACACIA_FIELDS,
                );
                #[allow(unused_imports)]
                use ::acacia_script_rs::__private::{BehaviorSlot, BehaviorSlotFallback};
                __acacia_record.behavior = (&::acacia_script_rs::__private::Probe::<#ident>(
                    ::core::marker::PhantomData)).behavior_slot();
                __acacia_record.execution_order = #execution_order;
                __acacia_record.presentation = #presentation;
                #requires_assign
                __acacia_record.former_names = &[#(#former_names),*];
                __acacia_record.network_type_id =
                    ::acacia_script_rs::__private::ScriptTypeId::from_name(#network_name).value();
                let (__acacia_rpc_methods, __acacia_rpc_thunk) =
                    (&::acacia_script_rs::__private::Probe::<#ident>(::core::marker::PhantomData)).rpc_slot();
                __acacia_record.rpc_methods = __acacia_rpc_methods;
                __acacia_record.invoke_rpc = __acacia_rpc_thunk;
                use ::acacia_script_rs::__private::{MethodSlot as _, MethodSlotFallback as _};
                (__acacia_record.methods, __acacia_record.invoke_method) =
                    (&::acacia_script_rs::__private::Probe::<#ident>(::core::marker::PhantomData)).method_slot();
                __acacia_record.field_access = ::core::option::Option::Some(
                    ::acacia_script_rs::__private::field_access::<#ident>(),
                );
                #defaults_build
                #claims_assign
                __acacia_record
            }

            #[::acacia_script_rs::__private::linkme::distributed_slice(
                ::acacia_script_rs::__private::SCRIPT_RECORD_BUILDERS
            )]
            #[linkme(crate = ::acacia_script_rs::__private::linkme)]
            static __ACACIA_REGISTER: fn() -> ::acacia_script_rs::__private::ScriptRecord =
                __acacia_build;
        };
    }
}

/// Expand a `#[data]` application: the struct (`#[field]` stripped), its
/// value-tree codec, its authored-field deserializer, and registration into the
/// plugin's data-record slice. Data types carry no component identity or script dispatch machinery.
pub fn data(input: &DataInput) -> TokenStream {
    let ident = &input.ident;
    let item = &input.item;
    let codec = data_codec(input);
    let (field_idents, field_keys, field_types) = field_parts(&input.fields);
    let field_count = field_idents.len();
    let deserialize_impl = deserialize_fields(ident, &input.fields);
    let bound_assertions = bound_assertions(ident, &field_types, false);
    let fields_static = field_metadata(&field_keys, &field_types, field_count, &input.fields);
    let defaults_build = field_defaults(&field_keys, &field_idents, &field_types, ident);

    quote! {
        #item

        impl ::acacia_script_rs::__private::Resource for #ident {}

        impl ::acacia_script_rs::__private::Asset for #ident {
            const TYPE_NAME: &'static ::core::primitive::str =
                <Self as ::acacia_script_rs::__private::acacia_tree::TreeObject>::SIMPLE_NAME;
        }

        #codec

        #deserialize_impl

        const _: () = {
            #bound_assertions

            const __ACACIA_DATA_NAME: &::core::primitive::str =
                <#ident as ::acacia_script_rs::__private::acacia_tree::TreeObject>::NAME;

            #fields_static

            fn __acacia_build() -> ::acacia_script_rs::__private::DataRecord {
                let mut __acacia_record =
                    ::acacia_script_rs::__private::make_data_record::<#ident>(
                        __ACACIA_DATA_NAME,
                        ::acacia_script_rs::__private::field_deserialize_thunk::<#ident>,
                        &__ACACIA_FIELDS,
                    );
                #defaults_build
                __acacia_record
            }

            #[::acacia_script_rs::__private::linkme::distributed_slice(
                ::acacia_script_rs::__private::DATA_RECORD_BUILDERS
            )]
            #[linkme(crate = ::acacia_script_rs::__private::linkme)]
            static __ACACIA_REGISTER: fn() -> ::acacia_script_rs::__private::DataRecord =
                __acacia_build;
        };
    }
}

/// The record's `presentation`: where `#[script(menu = ..., menu_order = ...,
/// hide_in_menu)]` places the script in the editor's Add Component menu, the
/// `help_url` and `icon` its inspector header shows, and whether it is a
/// `selection_base`.
fn presentation(presentation: &Presentation) -> TokenStream {
    let optional = |text: &Option<syn::LitStr>| match text {
        Some(text) => quote!(::core::option::Option::Some(#text)),
        None => quote!(::core::option::Option::None),
    };
    let menu = optional(&presentation.menu);
    let help_url = optional(&presentation.help_url);
    let icon = match &presentation.icon {
        Some(icon) => quote!(::core::option::Option::Some(#icon)),
        None => quote!(::core::option::Option::Some(
            ::acacia_script_rs::__private::EditorIcons::SCRIPT
        )),
    };
    let order = presentation.menu_order;
    let hidden = presentation.hide_in_menu;
    let selection_base = presentation.selection_base;
    quote! {
        ::acacia_script_rs::__private::ScriptPresentation {
            menu: #menu,
            menu_order: #order,
            hide_in_menu: #hidden,
            help_url: #help_url,
            icon: #icon,
            selection_base: #selection_base,
        }
    }
}

/// The record's `requires`: one name thunk per type `#[script(requires(..))]`
/// lists, each the `Component` name that type registers its column under, so
/// a Rust script and an engine component resolve the same way. Nothing is
/// emitted when the script requires nothing.
fn requires(required: &[syn::Path]) -> (TokenStream, TokenStream) {
    if required.is_empty() {
        return (TokenStream::new(), TokenStream::new());
    }
    let count = required.len();
    let statics = quote! {
        static __ACACIA_REQUIRES: [fn() -> &'static ::core::primitive::str; #count] = [
            #( <#required as ::acacia_script_rs::__private::Component>::name, )*
        ];
    };
    let assign = quote! {
        __acacia_record.requires = &__ACACIA_REQUIRES;
    };
    (statics, assign)
}

/// A declared type's identity name derived from `CARGO_CRATE_NAME` and its
/// struct identifier.
fn derived_name(ident: &syn::Ident) -> TokenStream {
    let ident_str = ident.to_string();
    quote!(::core::concat!(::core::env!("CARGO_CRATE_NAME"), "::", #ident_str))
}

/// A data type's value-tree codec, the one its asset payload is read with: the
/// `#[field]` members under their keys, in UTF-8 key order, named by the given
/// `name` or the derived `<crate>::<Ident>`.
fn data_codec(input: &DataInput) -> TokenStream {
    let name = match &input.name {
        Some(name) => quote!(#name),
        None => derived_name(&input.ident),
    };
    let mut fields: Vec<StoredField> = input
        .fields
        .iter()
        .enumerate()
        .map(|(order, field)| StoredField {
            ident: field.ident.clone(),
            key: field.ident.to_string(),
            ty: field.ty.clone(),
            former_names: field.former_names.clone(),
            via_serde: false,
            order,
        })
        .collect();
    fields.sort_by(|left, right| left.key.cmp(&right.key));
    object_codec(&ObjectCodec {
        ident: &input.ident,
        name,
        former_names: &[],
        version: None,
        fields: &fields,
    })
}

#[cfg(test)]
#[path = "../tests/emit/mod.rs"]
mod tests;
