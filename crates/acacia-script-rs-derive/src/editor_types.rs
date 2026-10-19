//! The editor declaration attributes that go on a type: `#[overlay]`.
//!
//! Like the function attributes, each leaves its item untouched and appends a
//! `'static` declaration to `::acacia_script_rs::editor::EDITOR_DECLARATIONS`.
//! The type names what the C# twin's class attribute names; the editor reads
//! the declaration and never constructs the Rust type.

use proc_macro2::TokenStream;
use quote::quote;
use syn::parse::Parser;
use syn::{DeriveInput, Expr, ExprLit, Lit};

use crate::editor::{declaration, Args};

/// Expand `#[overlay(id = "..", title = "..", default_display = true)]` on a
/// type: a viewport overlay titled after the type unless `title` says otherwise.
pub fn overlay(attr: TokenStream, item: TokenStream) -> TokenStream {
    const LABEL: &str = "#[overlay]";
    const USAGE: &str = "#[overlay] takes `id = \"..\"`, then optional `title = \"..\"` and \
                         `default_display = <bool>`, as in \
                         #[overlay(id = \"studio.stats\", title = \"Stats\", default_display = true)]";
    let call_site = attr.clone();
    expand(LABEL, attr, item, |args, input| {
        let mut id = None;
        let mut title = None;
        let mut default_display = None;
        for arg in &args {
            let Some((key, lit)) = named_argument(arg) else {
                return Err(syn::Error::new_spanned(arg, USAGE));
            };
            match (key.as_str(), lit) {
                ("id", Lit::Str(value)) if id.is_none() => id = Some(value.clone()),
                ("title", Lit::Str(value)) if title.is_none() => title = Some(value.value()),
                ("default_display", Lit::Bool(value)) if default_display.is_none() => {
                    default_display = Some(value.value)
                }
                _ => return Err(syn::Error::new_spanned(arg, USAGE)),
            }
        }
        let Some(id) = id else {
            return Err(syn::Error::new_spanned(call_site, USAGE));
        };
        let name = &input.ident;
        let value = id.value();
        if let Some(error) = id_error(&value, "overlay id") {
            return Err(syn::Error::new_spanned(
                id,
                format!("{LABEL} on `{name}`: {error}"),
            ));
        }
        let title = title
            .filter(|title| !title.trim().is_empty())
            .unwrap_or_else(|| name.to_string());
        let default_display = default_display.unwrap_or(false);
        Ok(declaration(quote! {
            Overlay(::acacia_script_rs::editor::EditorOverlay {
                id: #value,
                title: #title,
                default_display: #default_display,
            })
        }))
    })
}

/// Parse the arguments and the type, reject generics, and emit the type
/// beside `declarations`.
fn expand(
    label: &str,
    attr: TokenStream,
    item: TokenStream,
    declarations: impl FnOnce(Args, &DeriveInput) -> syn::Result<TokenStream>,
) -> TokenStream {
    let expanded = syn::parse2::<DeriveInput>(item.clone()).and_then(|input| {
        if !input.generics.params.is_empty() || input.generics.where_clause.is_some() {
            let name = &input.ident;
            return Err(syn::Error::new_spanned(
                &input.generics,
                format!("{label} type `{name}` must not be generic"),
            ));
        }
        let args = Args::parse_terminated.parse2(attr)?;
        let declarations = declarations(args, &input)?;
        Ok(quote! {
            #input

            const _: () = {
                #declarations
            };
        })
    });
    expanded.unwrap_or_else(|error| {
        let error = error.to_compile_error();
        quote! { #error #item }
    })
}

/// The name and literal value of a `name = <literal>` argument.
fn named_argument(arg: &Expr) -> Option<(String, &Lit)> {
    let Expr::Assign(assign) = arg else {
        return None;
    };
    let Expr::Path(path) = assign.left.as_ref() else {
        return None;
    };
    let Expr::Lit(ExprLit { lit, .. }) = assign.right.as_ref() else {
        return None;
    };
    Some((path.path.get_ident()?.to_string(), lit))
}

/// The C# id rules: not empty, no surrounding whitespace.
fn id_error(id: &str, label: &str) -> Option<String> {
    if id.trim().is_empty() {
        return Some(format!("the {label} must not be empty"));
    }
    if id.trim() != id {
        return Some(format!(
            "{label} '{id}' must not have leading or trailing whitespace"
        ));
    }
    None
}
