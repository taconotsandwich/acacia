use crate::paths::{EDITOR_API, SCRIPT_API};
use proc_macro2::TokenStream;
use quote::quote;
use syn::parse::{Parse, ParseStream};

#[derive(Clone, Copy)]
enum Kind {
    Component,
    Drawer,
    TypedDrawer,
}

struct InspectorArgs<T> {
    target: T,
    supports_multi_edit: bool,
}

impl<T: Parse> Parse for InspectorArgs<T> {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let target: T = input.parse()?;
        let mut supports_multi_edit = false;
        while input.peek(syn::Token![,]) {
            let _: syn::Token![,] = input.parse()?;
            if input.is_empty() {
                break;
            }
            let ident: syn::Ident = input.parse()?;
            if ident != "supports_multi_edit" {
                return Err(syn::Error::new_spanned(
                    ident,
                    "Expected supports_multi_edit = true|false",
                ));
            }
            let _: syn::Token![=] = input.parse()?;
            let flag: syn::LitBool = input.parse()?;
            supports_multi_edit = flag.value;
        }
        Ok(Self {
            target,
            supports_multi_edit,
        })
    }
}

pub(crate) fn expand(attr: TokenStream, item: TokenStream, drawer: bool) -> TokenStream {
    expand_kind(attr, item, if drawer { Kind::Drawer } else { Kind::Component })
}
pub(crate) fn field_drawer(attr: TokenStream, item: TokenStream) -> TokenStream {
    expand_kind(attr, item, Kind::TypedDrawer)
}
fn expand_kind(attr: TokenStream, item: TokenStream, kind: Kind) -> TokenStream {
    crate::syn_ext::expand_keeping_item(&item, || registration(attr, &item, kind))
}
fn registration(attr: TokenStream, item: &TokenStream, kind: Kind) -> syn::Result<TokenStream> {
    let drawer = !matches!(kind, Kind::Component);
    let expected = if drawer { "FieldDrawer" } else { "ComponentEditor" };
    let input = crate::syn_ext::parse_concrete_impl(
        item,
        expected,
        &format!("This attribute requires a concrete impl {expected} for Type"),
    )?;
    let (key, supports_multi_edit) = if matches!(kind, Kind::TypedDrawer) {
        let args: InspectorArgs<syn::Type> = syn::parse2(attr)?;
        let attribute = args.target;
        (
            quote!(<#attribute as #SCRIPT_API::InspectorAttribute>::NAME),
            args.supports_multi_edit,
        )
    } else {
        let args: InspectorArgs<syn::LitStr> = syn::parse2(attr)?;
        let key = args.target;
        if key.value().trim().is_empty() || key.value().trim() != key.value() {
            return Err(syn::Error::new_spanned(
                key,
                "An inspector declaration needs a nonempty canonical descriptor key",
            ));
        }
        (quote!(#key), args.supports_multi_edit)
    };
    let ty = &input.self_ty;
    let name = quote!(::core::concat!(::core::module_path!(), "::", ::core::stringify!(#ty)));
    let (declaration_kind, create) = if drawer {
        (
            quote!(FieldDrawer(#SCRIPT_API::EditorFieldDrawer {
                attribute: #key,
                drawer_type: #name,
                supports_multi_edit: #supports_multi_edit,
            })),
            quote!(Drawer(#EDITOR_API::create_field_drawer::<#ty>)),
        )
    } else {
        (
            quote!(ComponentEditor(#SCRIPT_API::EditorComponentEditor {
                component_type: #key,
                editor_type: #name,
                supports_multi_edit: #supports_multi_edit,
            })),
            quote!(Component(#EDITOR_API::create_component_editor::<#ty>)),
        )
    };
    let guard = if drawer { unique_guard(&key, ty) } else { quote!() };
    let factory = quote! {
        #guard
        #[#EDITOR_API::linkme::distributed_slice(#EDITOR_API::EDITOR_INSPECTOR_FACTORIES)]
        #[linkme(crate = #EDITOR_API::linkme)]
        static FACTORY: #EDITOR_API::InspectorFactory = #EDITOR_API::InspectorFactory {
            declaration: &__ACACIA_EDITOR_DECLARATION,
            create: #EDITOR_API::InspectorFactoryKind::#create,
        };
    };
    let declaration = crate::editor::declaration_with(declaration_kind, factory);
    Ok(quote!(#input #declaration))
}
fn unique_guard(key: &TokenStream, ty: &syn::Type) -> TokenStream {
    // A single registration infers Drawer; a second implementation at this
    // crate's level makes that inference ambiguous, including type aliases.
    // The local drawer type satisfies the orphan rule without global macro
    // state or a link-only diagnostic that cargo check would miss.
    let identity = quote!(#SCRIPT_API::field_drawer_identity(#key));
    let level = quote!(#SCRIPT_API::field_drawer_identity(::core::concat!(
        ::core::env!("CARGO_PKG_NAME"),
        "/",
        ::core::env!("CARGO_PKG_VERSION"),
        "/",
        ::core::env!("CARGO_CRATE_NAME")
    )));
    quote! {
        const _: () = assert!(!(#key).is_empty(), "A field drawer attribute must have a name");
        impl #EDITOR_API::OneFieldDrawerPerAttributeAtThisLevel<{#level}, #ty>
            for #EDITOR_API::FieldDrawerAttributeKey<{#identity}> {}
        const _: () = {
            fn require_one_field_drawer_for_this_attribute<Drawer>()
            where #EDITOR_API::FieldDrawerAttributeKey<{#identity}>:
                #EDITOR_API::OneFieldDrawerPerAttributeAtThisLevel<{#level}, Drawer>
            {}
            let _ = require_one_field_drawer_for_this_attribute::<_>;
        };
    }
}

#[cfg(test)]
#[path = "tests/editor_inspectors.rs"]
mod tests;
