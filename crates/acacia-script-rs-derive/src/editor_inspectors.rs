use proc_macro2::TokenStream;
use quote::quote;

#[derive(Clone, Copy)]
enum Kind {
    Component,
    Drawer,
    TypedDrawer,
}

pub(crate) fn expand(attr: TokenStream, item: TokenStream, drawer: bool) -> TokenStream {
    expand_kind(
        attr,
        item,
        if drawer {
            Kind::Drawer
        } else {
            Kind::Component
        },
    )
}
pub(crate) fn field_drawer(attr: TokenStream, item: TokenStream) -> TokenStream {
    expand_kind(attr, item, Kind::TypedDrawer)
}
fn expand_kind(attr: TokenStream, item: TokenStream, kind: Kind) -> TokenStream {
    registration(attr, &item, kind).unwrap_or_else(|error| {
        let error = error.to_compile_error();
        quote!(#error #item)
    })
}
fn registration(attr: TokenStream, item: &TokenStream, kind: Kind) -> syn::Result<TokenStream> {
    let input: syn::ItemImpl = syn::parse2(item.clone())?;
    let drawer = !matches!(kind, Kind::Component);
    let expected = if drawer {
        "FieldDrawer"
    } else {
        "ComponentEditor"
    };
    if !input.trait_.as_ref().is_some_and(|(_, path, _)| {
        path.segments
            .last()
            .is_some_and(|part| part.ident == expected)
    }) || !input.generics.params.is_empty()
        || input.generics.where_clause.is_some()
    {
        return Err(syn::Error::new_spanned(
            &input,
            format!("This attribute requires a concrete impl {expected} for Type"),
        ));
    }
    let key = if matches!(kind, Kind::TypedDrawer) {
        let attribute: syn::Type = syn::parse2(attr)?;
        quote!(<#attribute as ::acacia_script_rs::InspectorAttribute>::NAME)
    } else {
        let key: syn::LitStr = syn::parse2(attr)?;
        if key.value().trim().is_empty() || key.value().trim() != key.value() {
            return Err(syn::Error::new_spanned(
                key,
                "An inspector declaration needs a nonempty canonical descriptor key",
            ));
        }
        quote!(#key)
    };
    let ty = &input.self_ty;
    let name = quote!(::core::concat!(
        ::core::module_path!(),
        "::",
        ::core::stringify!(#ty)
    ));
    let (declaration_kind, create) = if drawer {
        (
            quote!(FieldDrawer(::acacia_script_rs::editor::EditorFieldDrawer { attribute: #key, drawer_type: #name })),
            quote!(Drawer(::acacia_editor_rs::__private::create_field_drawer::<#ty>)),
        )
    } else {
        (
            quote!(ComponentEditor(::acacia_script_rs::editor::EditorComponentEditor { component_type: #key, editor_type: #name })),
            quote!(Component(::acacia_editor_rs::__private::create_component_editor::<#ty>)),
        )
    };
    let guard = if drawer {
        unique_guard(&key, ty)
    } else {
        quote!()
    };
    let factory = quote! {
        #guard
        #[::acacia_script_rs::editor::linkme::distributed_slice(::acacia_editor_rs::__private::EDITOR_INSPECTOR_FACTORIES)]
        #[linkme(crate = ::acacia_script_rs::editor::linkme)]
        static FACTORY: ::acacia_editor_rs::__private::InspectorFactory = ::acacia_editor_rs::__private::InspectorFactory {
            declaration: &__ACACIA_EDITOR_DECLARATION,
            create: ::acacia_editor_rs::__private::InspectorFactoryKind::#create,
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
    let identity = quote!(::acacia_script_rs::__private::field_drawer_identity(#key));
    let level = quote!(::acacia_script_rs::__private::field_drawer_identity(
        ::core::concat!(
            ::core::env!("CARGO_PKG_NAME"),
            "/",
            ::core::env!("CARGO_PKG_VERSION"),
            "/",
            ::core::env!("CARGO_CRATE_NAME")
        )
    ));
    quote! {
        const _: () = assert!(!(#key).is_empty(), "A field drawer attribute must have a name");
        impl ::acacia_editor_rs::__private::OneFieldDrawerPerAttributeAtThisLevel<{#level}, #ty>
            for ::acacia_editor_rs::__private::FieldDrawerAttributeKey<{#identity}> {}
        const _: () = {
            fn require_one_field_drawer_for_this_attribute<Drawer>()
            where ::acacia_editor_rs::__private::FieldDrawerAttributeKey<{#identity}>:
                ::acacia_editor_rs::__private::OneFieldDrawerPerAttributeAtThisLevel<{#level}, Drawer>
            {}
            let _ = require_one_field_drawer_for_this_attribute::<_>;
        };
    }
}
