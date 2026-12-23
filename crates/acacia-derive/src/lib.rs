#![forbid(unsafe_code)]

use proc_macro::TokenStream;
use syn::{DeriveInput, parse_macro_input};

mod component;
mod native_export;
mod node_component;
mod paths;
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
/// `#[component(clone = copy | skip | skip_entity | never)]` declares
/// `Component::CLONE`, what cloning an entity does with the component. Copy
/// is the default and requires `Clone`. A struct field marked `#[entities]`
/// holds entities a clone redirects: the derive implements
/// `acacia_ecs::component::MapEntities` over the marked fields and declares
/// the copy with `ComponentClone::copy_mapping_entities`. A copied component
/// with an unmarked field whose type names `Entity` does not compile: a plain
/// copy would keep pointing at the original's target.
///
/// # Example
///
/// ```ignore
/// use acacia_ecs::{Component, Entity};
///
/// #[derive(Clone, Component)]
/// #[component(enableable)]
/// struct Follow {
///     #[entities]
///     pub target: Entity,
///     pub distance: f32,
/// }
///
/// assert_eq!(Follow::name(), "Follow");
/// assert!(Follow::ENABLEABLE);
/// ```
#[proc_macro_derive(Component, attributes(component, entities))]
pub fn derive_component(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    component::expand(&input)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// Derive `acacia_node::NodeComponent` for an authored component struct.
///
/// From the struct's field list this generates the component's
/// `ComponentDescriptor` — stable key, schema and display names, category,
/// classification, dimension, role, and one `FieldDescriptor` per authored field
/// in declaration order — together with the encoder, the decoder and the
/// default-value factory. Leaf conversions come from the field type's own
/// `acacia_node::DescriptorField` implementation.
///
/// The container spells `key` (required, the UUIDv5 seed for the descriptor id
/// and every field id), `category` (required), and optionally `name`,
/// `display`, `classification`, `dimension` and `role`, the one role (`Client`
/// or `Server`) whose games the component belongs to. A field spells `rename`,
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
