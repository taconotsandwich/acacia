use proc_macro2::TokenStream;
use quote::quote;
use syn::{ItemFn, LitByteStr, parse_quote};

pub(crate) fn expand(input: TokenStream) -> syn::Result<TokenStream> {
    let mut function: ItemFn = syn::parse2(input)?;
    let name = function.sig.ident.to_string();
    if !name.starts_with("acacia_") {
        return Ok(quote!(#function));
    }
    let directive = LitByteStr::new(
        format!(" /EXPORT:{name} ").as_bytes(),
        function.sig.ident.span(),
    );
    let length = directive.value().len();
    // MSVC does not export an executable's no_mangle functions by default.
    // A COFF directive retains the entry point and exposes the host's live state.
    function.block.stmts.insert(
        0,
        parse_quote! {
            #[used]
            #[unsafe(link_section = ".drectve")]
            static __ACACIA_EXPORT: [u8; #length] = *#directive;
        },
    );
    Ok(quote!(#function))
}

#[cfg(test)]
#[path = "tests/native_export/mod.rs"]
mod tests;
