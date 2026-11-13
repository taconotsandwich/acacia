//! Code generation for `#[script]` and `#[data]`.
//!
//! All generated paths go through `::acacia_script_rs::__private::*`. The record
//! is assembled by a runtime *builder* function (not a `const`) because the
//! callback slots are resolved by autoref-specialization probes, which `const`
//! evaluation cannot run; the builder is registered into a `linkme` distributed
//! slice so registration is automatic and cannot be forgotten.

use proc_macro2::TokenStream;
use quote::{format_ident, quote};

use crate::parse::{DataInput, FieldAttr, FieldSpec, Presentation, ScriptInput};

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
    let read_keys = read_keys(&input.fields);
    let deserialize_impl = deserialize_fields(ident, &field_idents, &read_keys, &field_types);
    let capture_impl = capture_fields(ident, &field_idents, &field_keys, &field_types);
    let bound_assertions = bound_assertions(ident, &field_types, true);
    let fields_static = field_metadata(&field_keys, &field_types, field_count, &input.fields);

    let rr_names: Vec<String> = input
        .access
        .resource_reads
        .iter()
        .map(|c| c.name.clone())
        .collect();
    let rw_names: Vec<String> = input
        .access
        .resource_writes
        .iter()
        .map(|c| c.name.clone())
        .collect();
    let er_names: Vec<String> = input
        .access
        .event_reads
        .iter()
        .map(|c| c.name.clone())
        .collect();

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

            fn name() -> &'static ::core::primitive::str {
                #name
            }
        }

        impl ::acacia_script_rs::__private::EnableableComponent for #ident {}
        impl ::acacia_script_rs::rpc::ScriptNetworkContract for #ident {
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
                    ::acacia_script_rs::ScriptTypeId::from_name(#network_name).0;
                let (__acacia_rpc_methods, __acacia_rpc_thunk) =
                    (&::acacia_script_rs::__private::Probe::<#ident>(::core::marker::PhantomData)).rpc_slot();
                __acacia_record.rpc_methods = __acacia_rpc_methods;
                __acacia_record.invoke_rpc = __acacia_rpc_thunk;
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
/// authored-field deserializer, and registration into the plugin's data-record
/// slice. Data types carry no component identity or script dispatch machinery.
pub fn data(input: &DataInput) -> TokenStream {
    let ident = &input.ident;
    let item = &input.item;
    let name = derived_name(ident);
    let catalog_id = data_catalog_id(ident);
    let (field_idents, field_keys, field_types) = field_parts(&input.fields);
    let field_count = field_idents.len();
    let read_keys = read_keys(&input.fields);
    let deserialize_impl = deserialize_fields(ident, &field_idents, &read_keys, &field_types);
    let bound_assertions = bound_assertions(ident, &field_types, false);
    let fields_static = field_metadata(&field_keys, &field_types, field_count, &input.fields);
    let defaults_build = field_defaults(&field_keys, &field_idents, &field_types, ident);

    quote! {
        #item

        impl ::acacia_script_rs::__private::Resource for #ident {}

        impl ::acacia_script_rs::__private::Asset for #ident {
            const TYPE_NAME: &'static ::core::primitive::str = #catalog_id;
        }

        #deserialize_impl

        const _: () = {
            #bound_assertions

            const __ACACIA_DATA_NAME: &::core::primitive::str = #name;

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
            ::acacia_script_rs::EditorIcons::SCRIPT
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

/// A data type's catalog id: the crate name verbatim and the struct identifier
/// lowercased with the same ASCII rule as the host registry.
fn data_catalog_id(ident: &syn::Ident) -> TokenStream {
    let ident_lower = ident.to_string().to_ascii_lowercase();
    quote!(::core::concat!(::core::env!("CARGO_CRATE_NAME"), ".", #ident_lower))
}

/// Split authored fields into the parallel lists consumed by all shared field
/// emitters.
fn field_parts(fields: &[FieldSpec]) -> (Vec<&syn::Ident>, Vec<String>, Vec<&syn::Type>) {
    let idents = fields.iter().map(|field| &field.ident).collect();
    let keys = fields.iter().map(|field| field.ident.to_string()).collect();
    let types = fields.iter().map(|field| &field.ty).collect();
    (idents, keys, types)
}

/// The key each authored field is read from: its own name, or for a field with
/// `formerly_named` keys the first of its own and its former keys that was
/// authored, so its own key wins when both are.
fn read_keys(fields: &[FieldSpec]) -> Vec<TokenStream> {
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
fn deserialize_fields(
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

fn capture_fields(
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
fn bound_assertions(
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
fn field_metadata(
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

/// The eleven probe callsites, in `Callback::ALL` order, one per lifecycle
/// trait.
/// Each resolves to `Some(thunk)` or `None` by autoref specialization at the
/// concrete type - the `None` arm never names the trait method. Returns the
/// probe traits' imports and the callsites, in that order.
fn callback_slots(ident: &syn::Ident) -> (TokenStream, TokenStream) {
    let callbacks = [
        ("Awake", "awake_slot"),
        ("OnEnable", "on_enable_slot"),
        ("Start", "start_slot"),
        ("Update", "update_slot"),
        ("FixedUpdate", "fixed_update_slot"),
        ("LateUpdate", "late_update_slot"),
        ("OnDisable", "on_disable_slot"),
        ("OnDestroy", "on_destroy_slot"),
        ("OnApplicationQuit", "on_application_quit_slot"),
        (
            "OnApplicationFocusGained",
            "on_application_focus_gained_slot",
        ),
        ("OnApplicationFocusLost", "on_application_focus_lost_slot"),
    ];
    let methods: Vec<syn::Ident> = callbacks
        .iter()
        .map(|(_, method)| format_ident!("{method}"))
        .collect();
    // Both arms of each probe pair, since method syntax only sees a trait that
    // is in scope. Imported *anonymously*: a named import would bind twenty-two
    // `__private` names in the builder body, and those bindings shadow the
    // enclosing module - including the script's own type, which the callsites
    // below name.
    let probe_traits: Vec<syn::Ident> = callbacks
        .iter()
        .flat_map(|(callback, _)| {
            [
                format_ident!("{callback}Slot"),
                format_ident!("{callback}SlotFallback"),
            ]
        })
        .collect();
    let imports = quote! {
        #( use ::acacia_script_rs::__private::#probe_traits as _; )*
    };
    // The receiver is a `&Probe<_>`, not a value: the by-`&self` impl on
    // `Probe<T>` (gated on the trait) is then one autoref away and the
    // unconditional impl on `&Probe<T>` two, so method resolution prefers the
    // gated one when the trait is implemented and silently discards it (rather
    // than erroring on the unmet bound) when it is not - leaving the fallback.
    let slots = quote! {
        #(
            (&::acacia_script_rs::__private::Probe::<#ident>(
                ::core::marker::PhantomData,
            ))
            .#methods()
        ),*
    };
    (imports, slots)
}

/// Build one declared-access axis: a backing `static [AccessName; N]` (empty
/// axes emit no static) and the `AccessList` expression the builder passes in.
fn access_axis(name: &str, names: &[String]) -> (TokenStream, TokenStream) {
    if names.is_empty() {
        return (
            quote!(),
            quote!(::acacia_script_rs::__private::EMPTY_ACCESS),
        );
    }
    let array = format_ident!("{name}");
    let count = names.len();
    let entries = names
        .iter()
        .map(|n| quote!(::acacia_script_rs::__private::access_name(#n)));
    let decl = quote! {
        static #array: [::acacia_script_rs::__private::AccessName; #count] = [ #(#entries),* ];
    };
    let expr = quote!(::acacia_script_rs::__private::access_list(&#array));
    (decl, expr)
}

/// Build the layout-claim table: one `LayoutClaim` per resource/event access
/// entry, sized and aligned from the written path *in this compilation graph*,
/// so the host can compare against its own layout at access resolution. The
/// component axes carry no claims - a declared component name may be a sibling
/// script's *name*, which is not a resolvable type path from the script's
/// crate. Returns the backing static (empty when there are no claims) and the
/// record-mutation statements for the builder.
fn layout_claims(input: &ScriptInput) -> (TokenStream, TokenStream) {
    let axes = [
        (
            &input.access.resource_reads,
            quote!(CLAIM_AXIS_RESOURCE_READ),
        ),
        (
            &input.access.resource_writes,
            quote!(CLAIM_AXIS_RESOURCE_WRITE),
        ),
        (&input.access.event_reads, quote!(CLAIM_AXIS_EVENT_READ)),
    ];
    let entries: Vec<TokenStream> = axes
        .iter()
        .flat_map(|(list, axis)| {
            list.iter().map(move |claimed| {
                let name = &claimed.name;
                let path = &claimed.path;
                quote! {
                    ::acacia_script_rs::__private::layout_claim::<#path>(
                        #name,
                        ::acacia_script_rs::__private::#axis,
                    )
                }
            })
        })
        .collect();
    if entries.is_empty() {
        return (quote!(), quote!());
    }
    let count = entries.len();
    let decl = quote! {
        static __ACACIA_CLAIMS: [::acacia_script_rs::__private::LayoutClaim; #count] =
            [ #(#entries),* ];
    };
    let assign = quote! {
        __acacia_record.layout_claims = &__ACACIA_CLAIMS;
    };
    (decl, assign)
}

/// Build the field-defaults blob statements for the builder: render
/// `T::default()`, encode each `#[field]`'s value through its `FieldValue`
/// inverse, and leak the encoded bytes into the record (the manifest is `'static`
/// and built once). A field-less script emits nothing and the record's slice
/// stays empty.
fn field_defaults(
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

#[cfg(test)]
#[path = "tests/emit/mod.rs"]
mod tests;
