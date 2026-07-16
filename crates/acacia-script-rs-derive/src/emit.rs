//! Code generation for `#[script]` and `export_scripts!()`.
//!
//! All generated paths go through `::acacia_script_rs::__private::*`. The record
//! is assembled by a runtime *builder* function (not a `const`) because the
//! callback slots are resolved by autoref-specialization probes, which `const`
//! evaluation cannot run; the builder is registered into a `linkme` distributed
//! slice so registration is automatic and cannot be forgotten.

use proc_macro2::TokenStream;
use quote::{format_ident, quote};

use crate::parse::ScriptInput;

/// Expand a `#[script]` application: the struct (unchanged, `#[field]` stripped)
/// plus a hidden `const _` block that records the type into the plugin's script
/// registry.
pub fn script(input: &ScriptInput) -> TokenStream {
    let ident = &input.ident;
    let item = &input.item;

    let name = script_name(input);

    // The `#[field]` members, split into the three parallel lists the generated
    // deserialize impl zips: the target idents, the authored keys (the field
    // names), and the field types (whose `FieldValue` impl reads each value).
    let field_idents: Vec<&syn::Ident> = input.fields.iter().map(|f| &f.ident).collect();
    let field_keys: Vec<String> = input.fields.iter().map(|f| f.ident.to_string()).collect();
    let field_types: Vec<&syn::Type> = input.fields.iter().map(|f| &f.ty).collect();
    let field_count = field_idents.len();

    let (cr_static, cr_expr) = access_axis("__ACACIA_CR", &input.access.component_reads);
    let (cw_static, cw_expr) = access_axis("__ACACIA_CW", &input.access.component_writes);
    let (rr_static, rr_expr) = access_axis("__ACACIA_RR", &input.access.resource_reads);
    let (rw_static, rw_expr) = access_axis("__ACACIA_RW", &input.access.resource_writes);

    let (defaults_setup, defaults_arg) = field_defaults(ident, &field_idents, &field_keys);

    let slots = callback_slots(ident);

    quote! {
        #item

        // A Rust script struct *is* its ECS component (the blob column stores the
        // struct directly), so it carries the engine `Component` name seam. This
        // is what lets `ScriptCtx::get::<ThisScript>()` resolve the script's
        // host-issued component id by name - the same path engine components take.
        // The name is identical to the one the host registers the column under.
        impl ::acacia_script_rs::__private::Component for #ident {
            fn name() -> &'static ::core::primitive::str {
                #name
            }
        }

        // The authored-`#[field]` deserialize impl the attach router runs on a
        // freshly default-constructed instance: read each `#[field]` from the
        // authored table and assign it. Members without `#[field]` keep their
        // `Default`; a script with no `#[field]`s gets a no-op body.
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

        // All registration lives in an anonymous const so nothing leaks into the
        // enclosing module namespace.
        const _: () = {
            // `#[script]` requires `Default` (the construct thunk writes
            // `T::default()`) and `Clone` (the clone thunk deep-copies the blob
            // column on prototype instantiation); surface a clear error naming the
            // missing bound rather than a cryptic one from `make_record`.
            const _: fn() = || {
                fn __assert_default<T: ::core::default::Default>() {}
                fn __assert_clone<T: ::core::clone::Clone>() {}
                // Each `#[field]`'s type must be a supported authored-field type.
                // This bound is the compile probe: an unsupported type fails here
                // with the message from `FieldValue`'s `on_unimplemented`.
                fn __assert_field<T: ::acacia_script_rs::__private::FieldValue>() {}
                __assert_default::<#ident>();
                __assert_clone::<#ident>();
                #( __assert_field::<#field_types>(); )*
            };

            const __ACACIA_SCRIPT_NAME: &::core::primitive::str = #name;

            #cr_static
            #cw_static
            #rr_static
            #rw_static

            // The authored-field *metadata* table (Wave S commit 10): one
            // `FieldMeta` per `#[field]`, in declaration order, pairing the
            // authored key with the type's `FieldValue::KIND`. Const-evaluable
            // (both `field_meta` and `KIND` are const), so it is a plain static
            // the record points at. Empty (`[_; 0]`) for a field-less script.
            static __ACACIA_FIELDS:
                [::acacia_script_rs::__private::FieldMeta; #field_count] = [
                #(
                    ::acacia_script_rs::__private::field_meta(
                        #field_keys,
                        <#field_types as ::acacia_script_rs::__private::FieldValue>::KIND,
                    )
                ),*
            ];

            // Assemble the record at runtime: the probes below only resolve at a
            // concrete type, which `const` context cannot express - and the
            // default-field payload is serialized from a live `Default` instance,
            // which likewise is not a `const` operation.
            fn __acacia_build() -> ::acacia_script_rs::__private::ScriptRecord {
                use ::acacia_script_rs::__private::*;
                #defaults_setup
                ::acacia_script_rs::__private::make_record::<#ident>(
                    __ACACIA_SCRIPT_NAME,
                    ::acacia_script_rs::__private::field_deserialize_thunk::<#ident>,
                    [ #slots ],
                    [ #cr_expr, #cw_expr, #rr_expr, #rw_expr ],
                    &__ACACIA_FIELDS,
                    #defaults_arg,
                )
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

/// Expand `export_scripts!()`: the plugin's `_acacia_scripts_v1` ABI symbol.
pub fn export_scripts() -> TokenStream {
    quote! {
        /// Rust-script plugin manifest entry point (ABI `v1`). Walks the
        /// registration slice and returns a pointer to a `'static` manifest.
        #[no_mangle]
        pub extern "C-unwind" fn _acacia_scripts_v1(
        ) -> *const ::acacia_script_rs::__private::ScriptManifest {
            ::acacia_script_rs::__private::scripts_manifest()
        }
    }
}

/// The script's identity name: the migration rename verbatim, or the derived
/// `<crate>::<TypeIdent>` built from `CARGO_CRATE_NAME` and the struct ident.
fn script_name(input: &ScriptInput) -> TokenStream {
    match &input.rename {
        Some(lit) => quote!(#lit),
        None => {
            let ident_str = input.ident.to_string();
            quote!(::core::concat!(::core::env!("CARGO_CRATE_NAME"), "::", #ident_str))
        }
    }
}

/// The eight probe callsites, in `Callback::ALL` order, one per lifecycle trait.
/// Each resolves to `Some(thunk)` or `None` by autoref specialization at the
/// concrete type - the `None` arm never names the trait method.
fn callback_slots(ident: &syn::Ident) -> TokenStream {
    let methods = [
        format_ident!("awake_slot"),
        format_ident!("on_enable_slot"),
        format_ident!("start_slot"),
        format_ident!("update_slot"),
        format_ident!("fixed_update_slot"),
        format_ident!("late_update_slot"),
        format_ident!("on_disable_slot"),
        format_ident!("on_destroy_slot"),
    ];
    // The receiver is a `&Probe<_>`, not a value: the by-`&self` impl on
    // `Probe<T>` (gated on the trait) is then one autoref away and the
    // unconditional impl on `&Probe<T>` two, so method resolution prefers the
    // gated one when the trait is implemented and silently discards it (rather
    // than erroring on the unmet bound) when it is not - leaving the fallback.
    quote! {
        #( (&Probe::<#ident>(::core::marker::PhantomData)).#methods() ),*
    }
}

/// The default-field payload: a setup block that serializes a freshly
/// `Default`-constructed instance's `#[field]`s into leaked `'static` TOML bytes,
/// and the argument expression `make_record` receives.
///
/// A field-less script emits *no* setup (constructing `T::default()` only to read
/// nothing would be wasted work, and would trip `unused_mut`) and passes the
/// empty slice - so the record's default payload is honestly empty.
fn field_defaults(
    ident: &syn::Ident,
    field_idents: &[&syn::Ident],
    field_keys: &[String],
) -> (TokenStream, TokenStream) {
    if field_idents.is_empty() {
        return (quote!(), quote!(&[]));
    }
    let setup = quote! {
        // A live `Default` instance; each `#[field]` member's value is read out
        // of it below into the default-field payload.
        let __acacia_default = <#ident as ::core::default::Default>::default();
        let mut __acacia_defaults =
            ::acacia_script_rs::__private::DefaultFieldsBuilder::new();
        #(
            __acacia_defaults.field(#field_keys, &__acacia_default.#field_idents);
        )*
        let __acacia_default_fields = __acacia_defaults.finish();
    };
    (setup, quote!(__acacia_default_fields))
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
