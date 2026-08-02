use proc_macro::TokenStream;
use quote::quote;
use syn::{parse_macro_input, DeriveInput};

mod node_component;

/// Derive the `Component` trait for a struct or enum.
///
/// Generates an implementation of `acacia_ecs::component::Component` that
/// returns the type name as its `name()`.
///
/// # Example
///
/// ```ignore
/// use acacia_ecs::Component;
///
/// #[derive(Component)]
/// struct Health {
///     pub hp: u32,
/// }
///
/// assert_eq!(Health::name(), "Health");
/// ```
#[proc_macro_derive(Component)]
pub fn derive_component(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    let ident = &input.ident;
    let name_str = ident.to_string();

    let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();

    let expanded = quote! {
        impl #impl_generics acacia_ecs::component::Component for #ident #ty_generics #where_clause {
            fn name() -> &'static str {
                #name_str
            }
        }
    };

    TokenStream::from(expanded)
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
