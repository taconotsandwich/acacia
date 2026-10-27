//! `#[controls]`: typed Rust controls generated from an input asset at
//! compile time, with the ids the runtime gives the same asset.

#![forbid(unsafe_code)]

use proc_macro::TokenStream;
use syn::parse::{Parse, ParseStream};
use syn::punctuated::Punctuated;
use syn::{LitStr, Token};

mod asset;
mod emit;

/// Generates typed controls from an input asset.
///
/// On a unit struct, `#[controls("PlayerControls.acaciadata")]` reads the
/// asset, relative to the file the attribute is in. The struct gets one
/// constant per map, holding the map's typed action handles, and a module
/// named after the struct holds each map's handle type and, unless the map
/// has an untyped pass-through action, its fixed-step frame.
///
/// Every binding path and composite part must name a control a layout
/// declares: a built-in layout, or one of the files given as
/// `layouts = ["Pad.acaciadata"]`.
#[proc_macro_attribute]
pub fn controls(args: TokenStream, item: TokenStream) -> TokenStream {
    let source_file = proc_macro::Span::call_site().local_file();
    let args = syn::parse_macro_input!(args as Args);
    let item = syn::parse_macro_input!(item as syn::ItemStruct);
    emit::expand(source_file, &args, &item)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// `"Asset.acaciadata"`, then optionally `layouts = ["A.acaciadata", ...]`.
struct Args {
    asset: LitStr,
    layouts: Vec<LitStr>,
}

impl Parse for Args {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let asset = input.parse()?;
        let mut layouts = Vec::new();
        if input.parse::<Option<Token![,]>>()?.is_some() && !input.is_empty() {
            let key: syn::Ident = input.parse()?;
            if key != "layouts" {
                return Err(syn::Error::new(key.span(), "expected `layouts = [...]`"));
            }
            input.parse::<Token![=]>()?;
            let files;
            syn::bracketed!(files in input);
            layouts = Punctuated::<LitStr, Token![,]>::parse_terminated(&files)?
                .into_iter()
                .collect();
            input.parse::<Option<Token![,]>>()?;
        }
        if !input.is_empty() {
            return Err(input.error("unexpected argument"));
        }
        Ok(Self { asset, layouts })
    }
}
