//! `#[inspector_attribute]`, the Rust twin of a C# `InspectorAttribute`
//! subclass, and the field attribute `#[field(inspector = T { .. })]` records.
//!
//! The attribute type is data only: its fields are the attribute's
//! arguments, and the field's descriptor carries their literal values under
//! the type's derived `<crate>::<TypeIdent>` name. Nothing constructs the
//! type at runtime.

use proc_macro2::TokenStream;
use quote::quote;
use syn::ext::IdentExt;

use crate::parse::{InspectorAttr, InspectorLit};

/// Expand `#[inspector_attribute]` on a struct with named fields or none: the
/// struct, unchanged, and its `InspectorAttribute` name.
pub fn expand(attr: TokenStream, item: TokenStream) -> TokenStream {
    if !attr.is_empty() {
        return syn::Error::new_spanned(attr, "#[inspector_attribute] takes no arguments")
            .to_compile_error();
    }
    let input: syn::ItemStruct = match syn::parse2(item) {
        Ok(input) => input,
        Err(error) => {
            return syn::Error::new(error.span(), "#[inspector_attribute] goes on a struct")
                .to_compile_error();
        }
    };
    if !input.generics.params.is_empty() {
        return syn::Error::new_spanned(
            &input.generics,
            "#[inspector_attribute] goes on a non-generic struct",
        )
        .to_compile_error();
    }
    let fields: Vec<&syn::Ident> = match &input.fields {
        syn::Fields::Named(fields) => fields
            .named
            .iter()
            .filter_map(|field| field.ident.as_ref())
            .collect(),
        syn::Fields::Unit => Vec::new(),
        syn::Fields::Unnamed(fields) => {
            return syn::Error::new_spanned(
                fields,
                "#[inspector_attribute] goes on a struct with named fields, which are its \
                 arguments, or on a unit struct",
            )
            .to_compile_error();
        }
    };
    let ident = &input.ident;
    let name = ident.to_string();
    // The editor reads the fields off the field's descriptor and no Rust code
    // does, so read each once where nothing runs.
    let reads = (!fields.is_empty()).then(|| {
        quote! {
            const _: fn(&#ident) = |attribute: &#ident| {
                let _ = (#(&attribute.#fields,)*);
            };
        }
    });
    quote! {
        #input

        impl ::acacia_script_rs::__private::InspectorAttribute for #ident {
            const NAME: &'static str =
                ::core::concat!(::core::env!("CARGO_CRATE_NAME"), "::", #name);
        }

        #reads
    }
}

/// The `FieldAttribute::Inspector` one `inspector = T { .. }` argument
/// records. Assignments in a closure nothing calls check the supplied field
/// names and types without constructing the attribute or requiring its other
/// fields to be supplied.
pub fn field_attribute(inspector: &InspectorAttr) -> TokenStream {
    let private = quote!(::acacia_script_rs::__private);
    let InspectorAttr {
        ty,
        value,
        arguments,
    } = inspector;
    let assignments = match value {
        syn::Expr::Struct(value) => value
            .fields
            .iter()
            .map(|field| {
                let member = &field.member;
                let expression = &field.expr;
                quote!(attribute.#member = #expression;)
            })
            .collect::<Vec<_>>(),
        _ => Vec::new(),
    };
    let check = (!assignments.is_empty()).then(|| {
        quote! {
            const _: fn(&mut #ty) = |attribute| { #(#assignments)* };
        }
    });
    let arguments = arguments.iter().map(|(name, literal)| {
        let name = name.unraw().to_string();
        let value = match literal {
            InspectorLit::Bool(value) => quote!(Bool(#value)),
            InspectorLit::Int(value) => {
                let magnitude = proc_macro2::Literal::i64_suffixed(value.abs());
                if *value < 0 {
                    quote!(Int(-#magnitude))
                } else {
                    quote!(Int(#magnitude))
                }
            }
            InspectorLit::Float(value) => {
                let magnitude = proc_macro2::Literal::f64_suffixed(value.abs());
                if value.is_sign_negative() {
                    quote!(Float(-#magnitude))
                } else {
                    quote!(Float(#magnitude))
                }
            }
            InspectorLit::Str(text) => quote!(Str(#text)),
        };
        quote!(#private::InspectorArgument {
            name: #name,
            value: #private::InspectorValue::#value,
        })
    });
    quote!(#private::FieldAttribute::Inspector {
        name: {
            #check
            <#ty as #private::InspectorAttribute>::NAME
        },
        arguments: &[ #(#arguments),* ],
    })
}
