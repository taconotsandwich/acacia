//! The `#[data(..)]` arguments: only `name = ".."`, the canonical name a data type shares
//! with the managed data class of the same assets. A data type declares no access and runs
//! in no stage, so every script argument is refused.

use proc_macro2::TokenStream;
use syn::parse::Parser;
use syn::punctuated::Punctuated;
use syn::{Expr, Lit, LitStr, Meta, Token};

const USAGE: &str = "#[data] takes only `name = \"..\"`: a data type declares no access and runs \
                     in no stage";

const NAME_SHAPE: &str = "a data type's `name` is a dotted type name, as `Game.Items.Weapon`";

/// The `name` a `#[data(..)]` application gives, if any.
pub(crate) fn parse_data_name(attr: TokenStream) -> syn::Result<Option<LitStr>> {
    if attr.is_empty() {
        return Ok(None);
    }
    let entries = Punctuated::<Meta, Token![,]>::parse_terminated
        .parse2(attr.clone())
        .map_err(|_| syn::Error::new_spanned(&attr, USAGE))?;
    let mut name = None;
    for entry in entries {
        let Meta::NameValue(value) = &entry else {
            return Err(syn::Error::new_spanned(entry, USAGE));
        };
        if !value.path.is_ident("name") {
            return Err(syn::Error::new_spanned(entry, USAGE));
        }
        let Expr::Lit(literal) = &value.value else {
            return Err(syn::Error::new_spanned(&value.value, NAME_SHAPE));
        };
        let Lit::Str(text) = &literal.lit else {
            return Err(syn::Error::new_spanned(&value.value, NAME_SHAPE));
        };
        if name.is_some() {
            return Err(syn::Error::new_spanned(entry, "duplicate `name`"));
        }
        if !is_dotted_name(&text.value()) {
            return Err(syn::Error::new_spanned(text, NAME_SHAPE));
        }
        name = Some(text.clone());
    }
    Ok(name)
}

/// Whether `name` is identifier segments joined by `.`, the shape of a managed type's
/// canonical name.
fn is_dotted_name(name: &str) -> bool {
    name.split('.').all(|segment| {
        let mut chars = segment.chars();
        chars
            .next()
            .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
            && chars.all(|rest| rest.is_ascii_alphanumeric() || rest == '_')
    })
}
