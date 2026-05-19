use proc_macro::TokenStream;
use quote::quote;
use syn::{parse_macro_input, Data, DeriveInput, Fields};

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

/// Derive the `Reflect` trait from `acacia_reflect` for a named-field struct.
///
/// Generates:
/// - A static `TypeInfo` with field metadata (name, `TypeId`, offset, layout)
/// - `field()` / `field_mut()` accessors that delegate to each field
/// - `type_name()` returning `std::any::type_name::<Self>()`
///
/// All fields must themselves implement `Reflect`.
///
/// # Example
///
/// ```ignore
/// use acacia_derive::Reflect;
///
/// #[derive(Reflect)]
/// struct Transform {
///     pub x: f32,
///     pub y: f32,
/// }
/// ```
#[proc_macro_derive(Reflect)]
pub fn derive_reflect(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    let ident = &input.ident;
    let name_str = ident.to_string();

    let fields = match &input.data {
        Data::Struct(data_struct) => match &data_struct.fields {
            Fields::Named(named) => &named.named,
            _ => {
                return syn::Error::new_spanned(
                    ident,
                    "Reflect can only be derived for structs with named fields",
                )
                .to_compile_error()
                .into();
            }
        },
        _ => {
            return syn::Error::new_spanned(ident, "Reflect can only be derived for structs")
                .to_compile_error()
                .into();
        }
    };

    let field_names: Vec<_> = fields.iter().map(|f| f.ident.as_ref().unwrap()).collect();
    let field_name_strs: Vec<_> = field_names.iter().map(|n| n.to_string()).collect();
    let field_types: Vec<_> = fields.iter().map(|f| &f.ty).collect();

    let field_info_entries: Vec<_> = field_name_strs
        .iter()
        .zip(field_types.iter())
        .zip(field_names.iter())
        .map(|((name_str, ty), name)| {
            quote! {
                acacia_reflect::FieldInfo {
                    name: #name_str,
                    type_id: ::std::any::TypeId::of::<#ty>(),
                    offset: ::std::mem::offset_of!(#ident, #name),
                    layout: ::std::alloc::Layout::new::<#ty>(),
                }
            }
        })
        .collect();

    let field_match_arms: Vec<_> = field_name_strs
        .iter()
        .zip(field_names.iter())
        .map(|(name_str, name)| {
            quote! { #name_str => Some(&self.#name) }
        })
        .collect();

    let field_mut_match_arms: Vec<_> = field_name_strs
        .iter()
        .zip(field_names.iter())
        .map(|(name_str, name)| {
            quote! { #name_str => Some(&mut self.#name) }
        })
        .collect();

    let num_fields = field_info_entries.len();

    let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();

    let expanded = quote! {
        impl #impl_generics acacia_reflect::Reflect for #ident #ty_generics #where_clause {
            fn type_info() -> &'static acacia_reflect::TypeInfo {
                // For non-generic types, a plain `static OnceLock` would work.
                // For generic types, `static` items inside generic functions are
                // shared across all monomorphizations, so we use `Box::leak` to
                // create a per-concrete-type `&'static` reference. The leak
                // happens exactly once per concrete type and lives for the
                // entire program, which is expected for type metadata.
                use ::std::sync::OnceLock;
                use ::std::collections::HashMap;
                use ::std::any::TypeId;

                static REGISTRY: OnceLock<::std::sync::Mutex<HashMap<TypeId, &'static acacia_reflect::TypeInfo>>> =
                    OnceLock::new();

                let registry = REGISTRY.get_or_init(|| ::std::sync::Mutex::new(HashMap::new()));
                let type_id = TypeId::of::<#ident #ty_generics>();
                let mut map = registry.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(info) = map.get(&type_id) {
                    return info;
                }
                let fields: &'static [acacia_reflect::FieldInfo; #num_fields] =
                    Box::leak(Box::new([
                        #(#field_info_entries),*
                    ]));
                let info: &'static acacia_reflect::TypeInfo =
                    Box::leak(Box::new(acacia_reflect::TypeInfo {
                        name: #name_str,
                        type_id,
                        layout: ::std::alloc::Layout::new::<#ident #ty_generics>(),
                        fields,
                    }));
                map.insert(type_id, info);
                info
            }

            fn field(&self, name: &str) -> Option<&dyn acacia_reflect::Reflect> {
                match name {
                    #(#field_match_arms,)*
                    _ => None,
                }
            }

            fn field_mut(&mut self, name: &str) -> Option<&mut dyn acacia_reflect::Reflect> {
                match name {
                    #(#field_mut_match_arms,)*
                    _ => None,
                }
            }

            fn type_name(&self) -> &'static str {
                ::std::any::type_name::<Self>()
            }
        }
    };

    TokenStream::from(expanded)
}

/// Derive macro that re-exports serde's `Serialize` implementation.
///
/// This is a convenience wrapper so that downstream crates can write
/// `#[derive(AcaciaSerialize)]` instead of depending on serde directly.
/// The struct must also have `serde::Serialize` derived (or implemented
/// manually) -- this macro simply generates a marker trait impl and
/// delegates serialization to serde.
///
/// # Example
///
/// ```ignore
/// use acacia_derive::AcaciaSerialize;
/// use serde::Serialize;
///
/// #[derive(Serialize, AcaciaSerialize)]
/// struct Config {
///     pub width: u32,
///     pub height: u32,
/// }
/// ```
#[proc_macro_derive(AcaciaSerialize)]
pub fn derive_acacia_serialize(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    let ident = &input.ident;
    let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();

    // Generate a blanket marker trait impl so the engine can constrain on
    // `AcaciaSerialize` rather than `serde::Serialize`.
    let expanded = quote! {
        impl #impl_generics acacia_reflect::AcaciaSerialize for #ident #ty_generics #where_clause {}
    };

    TokenStream::from(expanded)
}
