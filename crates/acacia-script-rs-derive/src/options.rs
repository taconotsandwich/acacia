//! `#[options]`: marks a `#[serializable]` struct as an options type and
//! registers its [`PersistenceTypeSchema`] into `OPTIONS_SCHEMA_BUILDERS`,
//! mirroring C#'s `[Options]` attribute.

use proc_macro2::TokenStream;
use quote::quote;
use syn::spanned::Spanned;

pub(crate) fn expand(attr: TokenStream, item: TokenStream) -> TokenStream {
    match expand_inner(attr, item) {
        Ok(tokens) => tokens,
        Err(error) => error.to_compile_error(),
    }
}

fn expand_inner(attr: TokenStream, item: TokenStream) -> syn::Result<TokenStream> {
    if !attr.is_empty() {
        return Err(syn::Error::new(attr.span(), "`#[options]` takes no arguments"));
    }
    let parsed: syn::ItemStruct = syn::parse2(item)?;
    if !parsed.generics.params.is_empty() {
        return Err(syn::Error::new(
            parsed.generics.span(),
            "`#[options]` cannot be applied to a generic struct",
        ));
    }
    let ident = &parsed.ident;
    Ok(quote! {
        #parsed

        const _: () = {
            impl ::acacia_script_rs::__private::OptionsType for #ident {}

            #[::acacia_script_rs::__private::linkme::distributed_slice(
                ::acacia_script_rs::__private::OPTIONS_SCHEMA_BUILDERS
            )]
            #[linkme(crate = ::acacia_script_rs::__private::linkme)]
            static __ACACIA_OPTIONS_SCHEMA: fn() -> ::acacia_script_rs::__private::PersistenceTypeSchema =
                ::acacia_script_rs::__private::build_options_schema::<#ident>;
        };
    })
}
