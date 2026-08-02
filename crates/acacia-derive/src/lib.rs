use proc_macro::TokenStream;
use quote::quote;
use syn::{parse_macro_input, DeriveInput};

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
