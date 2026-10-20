use proc_macro2::TokenStream;
use quote::quote;
use syn::parse::Parser;

pub(crate) fn expand(attr: TokenStream, item: TokenStream, overlay: bool) -> TokenStream {
    match registration(attr, &item, overlay) {
        Ok(output) => output,
        Err(error) => {
            let error = error.to_compile_error();
            quote!(#error #item)
        }
    }
}

fn registration(attr: TokenStream, item: &TokenStream, overlay: bool) -> syn::Result<TokenStream> {
    let input: syn::ItemImpl = syn::parse2(item.clone())?;
    let expected = if overlay {
        "EditorOverlay"
    } else {
        "SettingsPage"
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
    let ty = &input.self_ty;
    let syn::Type::Path(path) = ty.as_ref() else {
        return Err(syn::Error::new_spanned(ty, "A panel needs a concrete type"));
    };
    let name = &path.path.segments.last().unwrap().ident;
    let create = if overlay {
        quote!(create_overlay::<#ty>)
    } else {
        quote!(create_settings_page::<#ty>)
    };
    let factory = quote! {
        #[::acacia_script_rs::editor::linkme::distributed_slice(::acacia_editor_rs::__private::EDITOR_PANEL_FACTORIES)]
        #[linkme(crate = ::acacia_script_rs::editor::linkme)]
        static FACTORY: ::acacia_editor_rs::__private::PanelFactory = ::acacia_editor_rs::__private::PanelFactory {
            declaration: &__ACACIA_EDITOR_DECLARATION,
            create: ::acacia_editor_rs::__private::#create,
        };
    };
    let args = crate::editor::Args::parse_terminated.parse2(attr.clone())?;
    let declaration = if overlay {
        crate::editor_types::overlay_declaration(args, name, &attr, factory)?
    } else {
        crate::editor_types::settings_declaration(args, name, &attr, factory)?
    };
    Ok(quote!(#input #declaration))
}
