#![forbid(unsafe_code)]

use proc_macro::TokenStream;
use quote::quote;
use syn::{DeriveInput, LitStr, parse_macro_input};

mod native_export;
mod node_component;
mod zone_override;

#[proc_macro_derive(ZoneOverride, attributes(zone_override, zone_field))]
pub fn derive_zone_override(input: TokenStream) -> TokenStream {
    zone_override::expand(parse_macro_input!(input as DeriveInput))
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// Export an Acacia C entry point from an MSVC executable or DLL.
#[proc_macro_attribute]
pub fn native_export(args: TokenStream, input: TokenStream) -> TokenStream {
    if !args.is_empty() {
        return syn::Error::new(proc_macro2::Span::call_site(), "native_export takes no arguments")
            .to_compile_error()
            .into();
    }
    native_export::expand(input.into())
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// Derive the `Component` trait for a struct or enum.
///
/// Generates an implementation of `acacia_ecs::component::Component` whose
/// `name()` is the type name, or the string given by
/// `#[component(name = "...")]`. `#[component(enableable)]` declares the type
/// enableable: it sets `Component::ENABLEABLE` and implements
/// `acacia_ecs::EnableableComponent`.
///
/// # Example
///
/// ```ignore
/// use acacia_ecs::Component;
///
/// #[derive(Component)]
/// #[component(enableable)]
/// struct Health {
///     pub hp: u32,
/// }
///
/// assert_eq!(Health::name(), "Health");
/// assert!(Health::ENABLEABLE);
/// ```
#[proc_macro_derive(Component, attributes(component))]
pub fn derive_component(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    let ident = &input.ident;
    let declaration = match ComponentDeclaration::parse(&input) {
        Ok(declaration) => declaration,
        Err(error) => return error.to_compile_error().into(),
    };
    let name_str = declaration.name.unwrap_or_else(|| ident.to_string());

    let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();

    let enableable = declaration.enableable;
    let enable_const = enableable.then(|| quote! { const ENABLEABLE: bool = true; });
    let capability = enableable.then(|| {
        quote! {
            impl #impl_generics acacia_ecs::component::EnableableComponent
                for #ident #ty_generics #where_clause {}
        }
    });
    let expanded = quote! {
        impl #impl_generics acacia_ecs::component::Component for #ident #ty_generics #where_clause {
            #enable_const

            fn name() -> &'static str {
                #name_str
            }
        }

        #capability
    };

    TokenStream::from(expanded)
}

/// What `#[component(...)]` declares on a derived component.
#[derive(Default)]
struct ComponentDeclaration {
    name: Option<String>,
    enableable: bool,
}

impl ComponentDeclaration {
    fn parse(input: &DeriveInput) -> syn::Result<Self> {
        let mut declaration = Self::default();
        for attr in input.attrs.iter().filter(|attr| attr.path().is_ident("component")) {
            attr.parse_nested_meta(|meta| {
                if meta.path.is_ident("enableable") {
                    declaration.enableable = true;
                    Ok(())
                } else if meta.path.is_ident("name") {
                    declaration.name = Some(meta.value()?.parse::<LitStr>()?.value());
                    Ok(())
                } else {
                    Err(meta.error("unsupported #[component] attribute; expected `enableable` or `name`"))
                }
            })?;
        }
        Ok(declaration)
    }
}

/// Derive `acacia_node::NodeComponent` for an authored component struct.
///
/// From the struct's field list this generates the component's
/// `ComponentDescriptor` — stable key, schema and display names, category,
/// classification, dimension, and one `FieldDescriptor` per authored field in
/// declaration order — together with the encoder, the decoder and the
/// default-value factory. Leaf conversions come from the field type's own
/// `acacia_node::DescriptorField` implementation.
///
/// The container spells `key` (required, the UUIDv5 seed for the descriptor id
/// and every field id), `category` (required), and optionally `name`,
/// `display`, `classification` and `dimension`. A field spells `rename`,
/// `display`, `default`, `skip`, `attribute` and `group`.
///
/// A field that occupies more than one authored key — a colour flattened into
/// scalars, a tagged enum spread over a type key and per-variant keys — names
/// an `acacia_node::DescriptorFieldGroup` adapter with `group`, and the adapter
/// supplies that field's keys, schema, defaults and both codecs in place of its
/// type's `DescriptorField`.
#[proc_macro_derive(NodeComponent, attributes(node_component))]
pub fn derive_node_component(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    node_component::expand(input)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}
