//! The editor declaration attributes: the code and play-mode hooks and
//! `#[menu_item]`.
//!
//! Each attribute leaves its function untouched and appends `'static`
//! declarations to `::acacia_script_rs::editor::EDITOR_DECLARATIONS`, the same
//! slice a hand-written declaration joins. The function itself is only named
//! by a signature check: the editor reads a Rust plugin's declarations from
//! its emitted document and never calls into the plugin.

use proc_macro2::TokenStream;
use quote::quote;
use syn::parse::Parser;
use syn::punctuated::Punctuated;
use syn::{Expr, ExprLit, Lit, Token};

pub(crate) type Args = Punctuated<Expr, Token![,]>;

/// Expand a hook attribute: `label` is how errors spell it, `kind` the
/// document's camelCase hook kind.
pub fn hook(label: &str, kind: &str, attr: TokenStream, item: TokenStream) -> TokenStream {
    expand(label, attr, item, |args, function| {
        let mut order = None;
        for arg in args {
            match order_argument(&arg) {
                Some(value) if order.is_none() => order = Some(order_value(value)?),
                _ => {
                    return Err(syn::Error::new_spanned(
                        arg,
                        format!("{label} takes only `order = <integer>`"),
                    ));
                }
            }
        }
        let order = order.unwrap_or(0);
        let method = function.sig.ident.to_string();
        Ok(declaration(quote! {
            Hook(::acacia_script_rs::editor::EditorHook {
                kind: #kind,
                type_name: ::core::module_path!(),
                method: #method,
                order: #order,
            })
        }))
    })
}

/// Expand `#[menu_item("Menu/Item", order = n)]`: a command named after the
/// path and the menu entry that invokes it, as the C# `[MenuItem]` lowers.
pub fn menu_item(attr: TokenStream, item: TokenStream) -> TokenStream {
    const LABEL: &str = "#[menu_item]";
    const USAGE: &str = "#[menu_item] takes a menu path, then an optional `order = <integer>`, \
                         as in #[menu_item(\"Tools/Bake\", order = 10)]";
    let call_site = attr.clone();
    expand(LABEL, attr, item, |args, function| {
        let mut args = args.into_iter();
        let path = match args.next() {
            Some(Expr::Lit(ExprLit {
                lit: Lit::Str(path),
                ..
            })) => path,
            Some(other) => return Err(syn::Error::new_spanned(other, USAGE)),
            None => return Err(syn::Error::new_spanned(call_site, USAGE)),
        };
        let mut order = None;
        for arg in args {
            match order_argument(&arg) {
                Some(value) if order.is_none() => order = Some(order_value(value)?),
                _ => return Err(syn::Error::new_spanned(arg, USAGE)),
            }
        }
        let order = order.unwrap_or(0);
        let value = path.value();
        if let Some(error) = menu_path_error(&value) {
            let name = &function.sig.ident;
            return Err(syn::Error::new_spanned(
                path,
                format!("{LABEL} on `{name}`: {error}"),
            ));
        }
        let segments: Vec<&str> = value.split('/').collect();
        let command_id = format!("menu:{value}");
        let display_name = segments[segments.len() - 1];
        let category = segments[0];
        let command = declaration(quote! {
            Command(::acacia_script_rs::editor::EditorCommand {
                id: #command_id,
                display_name: #display_name,
                category: #category,
                description: "",
            })
        });
        let menu = declaration(quote! {
            MenuItem(::acacia_script_rs::editor::EditorMenuItem {
                path: #value,
                command_id: #command_id,
                order: #order,
            })
        });
        Ok(quote! { #command #menu })
    })
}

/// Parse the arguments and the function, check its shape, and emit it beside
/// `declarations` in an anonymous const.
fn expand(
    label: &str,
    attr: TokenStream,
    item: TokenStream,
    declarations: impl FnOnce(Args, &syn::ItemFn) -> syn::Result<TokenStream>,
) -> TokenStream {
    let expanded = syn::parse2::<syn::ItemFn>(item.clone()).and_then(|function| {
        check_signature(label, &function.sig)?;
        let args = Args::parse_terminated.parse2(attr)?;
        let declarations = declarations(args, &function)?;
        let ident = &function.sig.ident;
        Ok(quote! {
            #function

            const _: () = {
                const _: fn() = #ident;
                #declarations
            };
        })
    });
    expanded.unwrap_or_else(|error| {
        let error = error.to_compile_error();
        quote! { #error #item }
    })
}

/// One element of the editor declaration slice.
pub(crate) fn declaration(kind: TokenStream) -> TokenStream {
    quote! {
        const _: () = {
            #[::acacia_script_rs::editor::linkme::distributed_slice(
                ::acacia_script_rs::editor::EDITOR_DECLARATIONS
            )]
            #[linkme(crate = ::acacia_script_rs::editor::linkme)]
            static __ACACIA_EDITOR_DECLARATION: ::acacia_script_rs::editor::EditorDeclaration =
                ::acacia_script_rs::editor::EditorDeclaration {
                    plugin: ::core::env!("CARGO_CRATE_NAME"),
                    kind: ::acacia_script_rs::editor::EditorDeclarationKind::#kind,
                };
        };
    }
}

fn check_signature(label: &str, sig: &syn::Signature) -> syn::Result<()> {
    let name = &sig.ident;
    if !sig.generics.params.is_empty() || sig.generics.where_clause.is_some() {
        return Err(syn::Error::new_spanned(
            &sig.generics,
            format!("{label} function `{name}` must not be generic"),
        ));
    }
    let unit_return = match &sig.output {
        syn::ReturnType::Default => true,
        syn::ReturnType::Type(_, ty) => {
            matches!(ty.as_ref(), syn::Type::Tuple(tuple) if tuple.elems.is_empty())
        }
    };
    if !sig.inputs.is_empty() || !unit_return || sig.asyncness.is_some() {
        return Err(syn::Error::new_spanned(
            sig,
            format!("{label} function `{name}` must take no parameters and return nothing"),
        ));
    }
    Ok(())
}

/// The value of an `order = <expr>` argument.
fn order_argument(arg: &Expr) -> Option<&Expr> {
    match arg {
        Expr::Assign(assign) => match assign.left.as_ref() {
            Expr::Path(path) if path.path.is_ident("order") => Some(assign.right.as_ref()),
            _ => None,
        },
        _ => None,
    }
}

fn order_value(expr: &Expr) -> syn::Result<i32> {
    const USAGE: &str = "`order` takes an integer literal";
    let (negated, inner) = match expr {
        Expr::Unary(syn::ExprUnary {
            op: syn::UnOp::Neg(_),
            expr,
            ..
        }) => (true, expr.as_ref()),
        other => (false, other),
    };
    let Expr::Lit(ExprLit {
        lit: Lit::Int(int), ..
    }) = inner
    else {
        return Err(syn::Error::new_spanned(expr, USAGE));
    };
    let magnitude: i64 = int.base10_parse()?;
    i32::try_from(if negated { -magnitude } else { magnitude })
        .map_err(|_| syn::Error::new_spanned(int, "`order` must fit in a 32-bit signed integer"))
}

/// The C# `[MenuItem]` path rules: a menu and an item, no blank segments, no
/// surrounding whitespace.
fn menu_path_error(path: &str) -> Option<String> {
    if path.trim().is_empty() {
        return Some("the menu path must not be empty".to_string());
    }
    if path.trim() != path {
        return Some(format!(
            "menu path '{path}' must not have leading or trailing whitespace"
        ));
    }
    if path.split('/').any(|segment| segment.trim().is_empty()) {
        return Some(format!(
            "menu path '{path}' must not contain empty segments"
        ));
    }
    if !path.contains('/') {
        return Some(format!(
            "menu path '{path}' must name a menu and an item, as in 'Tools/Bake'"
        ));
    }
    None
}
