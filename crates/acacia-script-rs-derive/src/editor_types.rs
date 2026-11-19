//! The editor declaration attributes that go on a type: `#[overlay]` and
//! `#[settings_page]`.
//!
//! Like the function attributes, each leaves its item untouched and appends a
//! `'static` declaration to `::acacia_script_rs::editor::EDITOR_DECLARATIONS`.
//! The type names what the C# twin's class attribute names; the editor reads
//! the declaration and never constructs the Rust type.

use proc_macro2::TokenStream;
use quote::quote;
use syn::parse::Parser;
use syn::{DeriveInput, Expr, ExprArray, ExprLit, Lit, LitStr};

use crate::editor::{Args, declaration};

/// Declare a window's identity, dock defaults and instance policy.
pub fn editor_window(attr: TokenStream, item: TokenStream) -> TokenStream {
    if syn::parse2::<syn::ItemImpl>(item.clone()).is_ok() {
        return crate::editor_windows::expand(attr, item);
    }
    expand("#[editor_window]", attr.clone(), item, |args, input| {
        window_declaration(args, &input.ident, &attr)
    })
}

pub(crate) fn window_declaration(
    args: Args,
    name: &syn::Ident,
    call_site: &TokenStream,
) -> syn::Result<TokenStream> {
    const USAGE: &str = "#[editor_window] takes `id = \"..\"`, optional `title`, `category`, \
                         `dock = \"Left\" | \"Right\" | \"Top\" | \"Bottom\" | \"Center\" | \"Floating\"`, \
                         `instances = \"Single\" | \"Multiple\"` \
                         and `opens = [(\"DataType\", \"extension\", order)]`";
    let mut values = std::collections::BTreeMap::new();
    let mut opens = None;
    for arg in &args {
        if let Some((key, Expr::Array(entries))) = crate::editor::named_argument(arg) {
            if key != "opens" || opens.is_some() {
                return Err(syn::Error::new_spanned(arg, USAGE));
            }
            opens = Some(window_opens(entries, USAGE)?);
            continue;
        }
        let Some((key, Lit::Str(value))) = named_argument(arg) else {
            return Err(syn::Error::new_spanned(arg, USAGE));
        };
        if !matches!(
            key.as_str(),
            "id" | "title" | "category" | "dock" | "instances"
        ) || values.insert(key, value.clone()).is_some()
        {
            return Err(syn::Error::new_spanned(arg, USAGE));
        }
    }
    let id = values
        .remove("id")
        .ok_or_else(|| syn::Error::new_spanned(call_site, USAGE))?;
    if let Some(error) = id_error(&id.value(), "window id") {
        return Err(syn::Error::new_spanned(id, error));
    }
    let id = id.value();
    let title = values
        .remove("title")
        .map(|value| value.value())
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| name.to_string());
    let category = values
        .remove("category")
        .map(|value| value.value())
        .unwrap_or_else(|| "General".to_owned());
    let dock = values
        .remove("dock")
        .unwrap_or_else(|| LitStr::new("Right", name.span()));
    if !matches!(
        dock.value().as_str(),
        "Left" | "Right" | "Top" | "Bottom" | "Center" | "Floating"
    ) {
        return Err(syn::Error::new_spanned(dock, USAGE));
    }
    let policy = values
        .remove("instances")
        .unwrap_or_else(|| LitStr::new("Single", name.span()));
    let policy = match policy.value().as_str() {
        "Single" => quote!(Single),
        "Multiple" => quote!(Multiple),
        _ => return Err(syn::Error::new_spanned(policy, USAGE)),
    };
    let opens = opens.unwrap_or_default();
    Ok(declaration(quote! {
        Window(::acacia_script_rs::editor::EditorWindow {
            id: #id,
            title: #title,
            category: #category,
            default_dock_area: #dock,
            instances: ::acacia_script_rs::editor::EditorWindowInstances::#policy,
            opens: &[#(#opens),*],
        })
    }))
}

/// `[("DataType", "extension", order)]`: the `EditorWindowOpens` literals.
fn window_opens(entries: &ExprArray, usage: &str) -> syn::Result<Vec<TokenStream>> {
    let string = |value: &Expr| match value {
        Expr::Lit(ExprLit {
            lit: Lit::Str(text),
            ..
        }) => Some(text.clone()),
        _ => None,
    };
    entries
        .elems
        .iter()
        .map(|entry| {
            let invalid = || syn::Error::new_spanned(entry, usage);
            let Expr::Tuple(tuple) = entry else {
                return Err(invalid());
            };
            let parts: Vec<_> = tuple.elems.iter().collect();
            let [data_type, extension, order] = parts[..] else {
                return Err(invalid());
            };
            let (Some(data_type), Some(extension)) = (string(data_type), string(extension)) else {
                return Err(invalid());
            };
            if let Some(error) = acacia_script_manifest::editor::window_opens_error(
                &data_type.value(),
                &extension.value(),
            ) {
                return Err(syn::Error::new_spanned(entry, error));
            }
            Ok(quote! {
                ::acacia_script_rs::editor::EditorWindowOpens {
                    data_type: #data_type,
                    extension: #extension,
                    order: #order,
                }
            })
        })
        .collect()
}

/// Expand `#[overlay(id = "..", title = "..", default_display = true)]` on a
/// type: a viewport overlay titled after the type unless `title` says otherwise.
pub fn overlay(attr: TokenStream, item: TokenStream) -> TokenStream {
    const LABEL: &str = "#[overlay]";
    if syn::parse2::<syn::ItemImpl>(item.clone()).is_ok() {
        return crate::editor_panels::expand(attr, item, true);
    }
    expand(LABEL, attr.clone(), item, |args, input| {
        overlay_declaration(args, &input.ident, &attr, quote!())
    })
}

pub(crate) fn overlay_declaration(
    args: Args,
    name: &syn::Ident,
    call_site: &TokenStream,
    factory: TokenStream,
) -> syn::Result<TokenStream> {
    const LABEL: &str = "#[overlay]";
    const USAGE: &str = "#[overlay] takes `id = \"..\"`, then optional `title = \"..\"` and `default_display = <bool>`, as in #[overlay(id = \"studio.stats\", title = \"Stats\", default_display = true)]";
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
    Ok(crate::editor::declaration_with(
        quote! {
            Overlay(::acacia_script_rs::editor::EditorOverlay {
                id: #value,
                title: #title,
                default_display: #default_display,
            })
        },
        factory,
    ))
}

/// Expand `#[settings_page("Project/Acme", scope = "user", keywords = ["a"])]`
/// on a type: a page of the settings window, stored in the project unless
/// `scope` says `"user"`.
pub fn settings_page(attr: TokenStream, item: TokenStream) -> TokenStream {
    const LABEL: &str = "#[settings_page]";
    if syn::parse2::<syn::ItemImpl>(item.clone()).is_ok() {
        return crate::editor_panels::expand(attr, item, false);
    }
    expand(LABEL, attr.clone(), item, |args, input| {
        settings_declaration(args, &input.ident, &attr, quote!())
    })
}

pub(crate) fn settings_declaration(
    args: Args,
    name: &syn::Ident,
    call_site: &TokenStream,
    factory: TokenStream,
) -> syn::Result<TokenStream> {
    const LABEL: &str = "#[settings_page]";
    const USAGE: &str = "#[settings_page] takes a settings path, then optional `scope = \"project\" | \"user\"` and `keywords = [\"..\", ..]`, as in #[settings_page(\"Project/Acme\", scope = \"user\", keywords = [\"acme\"])]";
    let mut args = args.into_iter();
    let path = match args.next() {
        Some(Expr::Lit(ExprLit {
            lit: Lit::Str(path),
            ..
        })) => path,
        Some(other) => return Err(syn::Error::new_spanned(other, USAGE)),
        None => return Err(syn::Error::new_spanned(call_site, USAGE)),
    };
    let mut scope = None;
    let mut keywords = None;
    for arg in args {
        match named_argument(&arg) {
            Some((key, Lit::Str(value))) if key == "scope" && scope.is_none() => {
                scope = Some(value.clone())
            }
            None if keywords.is_none() => match keyword_array(&arg) {
                Some(values) => keywords = Some(values),
                None => return Err(syn::Error::new_spanned(&arg, USAGE)),
            },
            _ => return Err(syn::Error::new_spanned(&arg, USAGE)),
        }
    }
    let value = path.value();
    if let Some(error) = settings_path_error(&value) {
        return Err(syn::Error::new_spanned(
            path,
            format!("{LABEL} on `{name}`: {error}"),
        ));
    }
    let scope = match scope {
        Some(scope) if !matches!(scope.value().as_str(), "project" | "user") => {
            return Err(syn::Error::new_spanned(
                scope,
                format!("{LABEL} on `{name}`: the scope must be \"project\" or \"user\""),
            ));
        }
        Some(scope) => scope.value(),
        None => "project".to_owned(),
    };
    let keywords = keywords.unwrap_or_default();
    if let Some(blank) = keywords
        .iter()
        .find(|keyword| keyword.value().trim().is_empty())
    {
        return Err(syn::Error::new_spanned(
            blank,
            format!("{LABEL} on `{name}`: a keyword must not be empty"),
        ));
    }
    Ok(crate::editor::declaration_with(
        quote! {
            SettingsPage(::acacia_script_rs::editor::EditorSettingsPage {
                path: #value,
                scope: #scope,
                keywords: &[#(#keywords),*],
            })
        },
        factory,
    ))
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

/// The string literals of a `keywords = ["..", ..]` argument.
fn keyword_array(arg: &Expr) -> Option<Vec<LitStr>> {
    let Expr::Assign(assign) = arg else {
        return None;
    };
    let Expr::Path(path) = assign.left.as_ref() else {
        return None;
    };
    let Expr::Array(ExprArray { elems, .. }) = assign.right.as_ref() else {
        return None;
    };
    if !path.path.is_ident("keywords") {
        return None;
    }
    elems
        .iter()
        .map(|elem| match elem {
            Expr::Lit(ExprLit {
                lit: Lit::Str(keyword),
                ..
            }) => Some(keyword.clone()),
            _ => None,
        })
        .collect()
}

/// The C# settings path rules: not empty, no surrounding whitespace, no
/// empty segments.
fn settings_path_error(path: &str) -> Option<String> {
    if path.trim().is_empty() {
        return Some("the settings path must not be empty".to_owned());
    }
    if path.trim() != path {
        return Some(format!(
            "settings path '{path}' must not have leading or trailing whitespace"
        ));
    }
    if path.split('/').any(|segment| segment.trim().is_empty()) {
        return Some(format!(
            "settings path '{path}' must not contain empty segments"
        ));
    }
    None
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

#[cfg(test)]
#[path = "tests/editor_types/window_tests/mod.rs"]
mod window_tests;
