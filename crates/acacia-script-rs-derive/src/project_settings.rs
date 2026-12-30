//! `#[project_settings("key")]`: marks a `#[data]` struct as a project
//! settings type and binds its stable settings key via `ProjectSettingsType`,
//! mirroring C#'s `[ProjectSettings("key")]` attribute.

use crate::paths::SCRIPT_API;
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
    let key: syn::LitStr = syn::parse2(attr).map_err(|err| {
        syn::Error::new(
            err.span(),
            "`#[project_settings(\"key\")]` expects a single settings key string literal",
        )
    })?;
    let key_value = key.value();
    if key_value.trim().is_empty() {
        return Err(syn::Error::new(
            key.span(),
            "`#[project_settings]` key must not be empty",
        ));
    }
    if key_value != key_value.trim() {
        return Err(syn::Error::new(
            key.span(),
            "`#[project_settings]` key must not have leading or trailing whitespace",
        ));
    }
    let parsed: syn::ItemStruct = syn::parse2(item)?;
    if !parsed.generics.params.is_empty() {
        return Err(syn::Error::new(
            parsed.generics.span(),
            "`#[project_settings]` cannot be applied to a generic struct",
        ));
    }
    let ident = &parsed.ident;
    Ok(quote! {
        #parsed

        const _: () = {
            impl #SCRIPT_API::ProjectSettingsType for #ident {
                const KEY: &'static str = #key;
            }

            #[#SCRIPT_API::linkme::distributed_slice(
                #SCRIPT_API::PROJECT_SETTINGS_CLAIMS
            )]
            #[linkme(crate = #SCRIPT_API::linkme)]
            static __ACACIA_PROJECT_SETTINGS_CLAIM: fn() -> #SCRIPT_API::RustProjectSettingsClaim<'static> =
                #SCRIPT_API::build_project_settings_claim::<#ident>;
        };
    })
}

#[cfg(test)]
mod tests {
    use super::expand_inner;
    use quote::quote;

    #[test]
    fn accepts_key_literal() {
        let out = expand_inner(
            quote!("combat"),
            quote!(
                struct CombatSettings {
                    max: i32,
                }
            ),
        )
        .unwrap();
        let text = out.to_string();
        assert!(text.contains("ProjectSettingsType"));
        assert!(text.contains("PROJECT_SETTINGS_CLAIMS"));
        assert!(text.contains("build_project_settings_claim"));
        assert!(text.contains("\"combat\""));
    }

    #[test]
    fn rejects_missing_or_blank_or_padded_key() {
        assert!(
            expand_inner(
                quote!(),
                quote!(
                    struct S;
                )
            )
            .is_err()
        );
        assert!(
            expand_inner(
                quote!("   "),
                quote!(
                    struct S;
                )
            )
            .is_err()
        );
        assert!(
            expand_inner(
                quote!(" combat "),
                quote!(
                    struct S;
                )
            )
            .is_err()
        );
        assert!(
            expand_inner(
                quote!(123),
                quote!(
                    struct S;
                )
            )
            .is_err()
        );
    }

    #[test]
    fn rejects_generic_struct() {
        assert!(
            expand_inner(
                quote!("combat"),
                quote!(
                    struct S<T>(T);
                )
            )
            .is_err()
        );
    }
}
