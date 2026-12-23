use crate::paths::EDITOR_API;
use proc_macro2::TokenStream;
use quote::quote;
use syn::parse::Parser;

pub(crate) fn expand(attr: TokenStream, item: TokenStream, overlay: bool) -> TokenStream {
    crate::syn_ext::expand_keeping_item(&item, || registration(attr, &item, overlay))
}

fn registration(attr: TokenStream, item: &TokenStream, overlay: bool) -> syn::Result<TokenStream> {
    let expected = if overlay { "EditorOverlay" } else { "SettingsPage" };
    let input = crate::syn_ext::parse_concrete_impl(
        item,
        expected,
        &format!("This attribute requires a concrete impl {expected} for Type"),
    )?;
    let ty = &input.self_ty;
    let name = crate::syn_ext::concrete_type_ident(ty.as_ref(), "A panel needs a concrete type")?;
    let create = if overlay {
        quote!(create_overlay::<#ty>)
    } else {
        quote!(create_settings_page::<#ty>)
    };
    let factory = quote! {
        #[#EDITOR_API::linkme::distributed_slice(
            #EDITOR_API::EDITOR_PANEL_FACTORIES
        )]
        #[linkme(crate = #EDITOR_API::linkme)]
        static FACTORY: #EDITOR_API::PanelFactory = #EDITOR_API::PanelFactory {
            declaration: &__ACACIA_EDITOR_DECLARATION,
            create: #EDITOR_API::#create,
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
