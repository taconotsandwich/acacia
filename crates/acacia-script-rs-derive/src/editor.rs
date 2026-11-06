//! The editor declaration attributes: the code and play-mode hooks,
//! `#[menu_item]`, `#[shortcut]` and `#[draw_gizmo]`.
//!
//! Attributes emit one declaration and its executable registration. Function
//! pointers stay in the editor image; hosts consume only declaration JSON.

use proc_macro2::TokenStream;
use quote::quote;
use syn::parse::Parser;
use syn::punctuated::Punctuated;
use syn::{Expr, ExprLit, Lit, Token};

pub(crate) type Args = Punctuated<Expr, Token![,]>;

#[derive(Clone, Copy)]
enum Signature {
    Plain,
    Gizmo,
    Menu,
}

/// Expand a hook attribute: `label` is how errors spell it, `kind` the
/// document's camelCase hook kind.
pub fn hook(label: &str, kind: &str, attr: TokenStream, item: TokenStream) -> TokenStream {
    expand(label, attr, item, Signature::Plain, |args, function| {
        let mut order = None;
        for arg in args {
            match named_argument(&arg) {
                Some((name, value)) if name == "order" && order.is_none() => {
                    order = Some(order_value(value)?)
                }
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
        let ident = &function.sig.ident;
        let callback = callback(
            kind,
            quote!(::core::module_path!()),
            &method,
            quote!(|_| {
                #ident();
                ::core::result::Result::Ok(::core::default::Default::default())
            }),
            order,
        );
        let declaration = declaration(quote! {
            Hook(::acacia_script_rs::editor::EditorHook {
                kind: #kind,
                type_name: ::core::module_path!(),
                method: #method,
                order: #order,
            })
        });
        Ok((quote!(fn()), quote!(#declaration #callback)))
    })
}

/// Expand `#[menu_item("Menu/Item", order = n, shortcut = "Ctrl+B")]`: a
/// command named after the path and the entry that invokes it, as the C#
/// `[MenuItem]` lowers. Under `Assets/` the entry is an asset action for any
/// asset, under `Create/` a create-menu entry; elsewhere a menu item.
pub fn menu_item(attr: TokenStream, item: TokenStream) -> TokenStream {
    const LABEL: &str = "#[menu_item]";
    const USAGE: &str = "#[menu_item] takes a menu path, then an optional `order = <integer>` \
                         `shortcut = \"<chord>\"` and `validate = <bool>`, as in #[menu_item(\"Tools/Bake\", order = 10)]";
    let call_site = attr.clone();
    expand(LABEL, attr, item, Signature::Menu, |args, function| {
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
        let mut shortcut = None;
        let mut validate = None;
        for arg in args {
            match named_argument(&arg) {
                Some((name, value)) if name == "order" && order.is_none() => {
                    order = Some(order_value(value)?)
                }
                Some((name, value)) if name == "shortcut" && shortcut.is_none() => {
                    shortcut = Some(string_value("shortcut", value)?)
                }
                Some((
                    name,
                    Expr::Lit(ExprLit {
                        lit: Lit::Bool(value),
                        ..
                    }),
                )) if name == "validate" && validate.is_none() => {
                    validate = Some(value.value);
                }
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
        let ident = &function.sig.ident;
        if validate.unwrap_or(false) {
            let callback = callback(
                "validator",
                quote!(::core::concat!(
                    ::core::module_path!(),
                    "::",
                    ::core::stringify!(#ident)
                )),
                &command_id,
                quote!(|_| ::core::result::Result::Ok(
                    if #ident() { "true" } else { "false" }.into()
                )),
                0,
            );
            return Ok((quote!(fn() -> bool), callback));
        }
        let callback = command_callback(&command_id, ident);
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
        let entry = declaration(match category {
            "Assets" => quote! {
                AssetAction(::acacia_script_rs::editor::EditorAssetAction {
                    id: #command_id,
                    menu_path: #value,
                    display_name: #display_name,
                    extensions: &[],
                    icon_id: "document",
                    order: #order,
                    command_id: ::core::option::Option::Some(#command_id),
                })
            },
            "Create" => quote! {
                NodeCreation(::acacia_script_rs::editor::EditorNodeCreation {
                    id: #command_id,
                    menu_path: #value,
                    display_name: #display_name,
                    dimension: "general",
                    components: &[],
                    icon_id: "document",
                    order: #order,
                    placement: "none",
                    command_id: ::core::option::Option::Some(#command_id),
                })
            },
            _ => quote! {
                MenuItem(::acacia_script_rs::editor::EditorMenuItem {
                    path: #value,
                    command_id: #command_id,
                    order: #order,
                })
            },
        });
        let shortcut = shortcut.map(|chord| {
            declaration(quote! {
                Shortcut(::acacia_script_rs::editor::EditorShortcut {
                    command_id: #command_id,
                    shortcut: #chord,
                    context: ::core::option::Option::None,
                })
            })
        });
        Ok((quote!(fn()), quote! { #command #entry #shortcut #callback }))
    })
}

/// Expand `#[draw_gizmo(Type, selected, not_selected)]`: a drawer for the
/// nodes carrying the script `Type`, in one or both selection states.
pub fn draw_gizmo(attr: TokenStream, item: TokenStream) -> TokenStream {
    const LABEL: &str = "#[draw_gizmo]";
    const USAGE: &str = "#[draw_gizmo] takes a marker type, `selected`, `not_selected` or both, \
                         and optional `component_id = \"game_crate::Type\"`, as in #[draw_gizmo(Turret, selected)]";
    let call_site = attr.clone();
    expand(LABEL, attr, item, Signature::Gizmo, |args, function| {
        let mut args = args.into_iter();
        let component = match args.next() {
            Some(Expr::Path(path)) if path.qself.is_none() => path.path,
            Some(other) => return Err(syn::Error::new_spanned(other, USAGE)),
            None => return Err(syn::Error::new_spanned(call_site, USAGE)),
        };
        let (mut selected, mut not_selected) = (false, false);
        let mut component_id = None;
        for arg in args {
            if let Some((name, value)) = named_argument(&arg)
                && name == "component_id"
                && component_id.is_none()
            {
                component_id = Some(string_value("component_id", value)?);
                continue;
            }
            let state = match &arg {
                Expr::Path(path) if path.path.is_ident("selected") => &mut selected,
                Expr::Path(path) if path.path.is_ident("not_selected") => &mut not_selected,
                _ => return Err(syn::Error::new_spanned(arg, USAGE)),
            };
            if std::mem::replace(state, true) {
                return Err(syn::Error::new_spanned(arg, USAGE));
            }
        }
        if !(selected || not_selected) {
            return Err(syn::Error::new_spanned(call_site, USAGE));
        }
        let script = component
            .segments
            .last()
            .map(|segment| segment.ident.to_string())
            .unwrap_or_default();
        let method = function.sig.ident.to_string();
        let component_id = component_id.map_or_else(
            || quote!(::core::concat!(::core::env!("CARGO_CRATE_NAME"), "::", #script)),
            |id| quote!(#id),
        );
        let declarations = declaration(quote! {
            GizmoDrawer(::acacia_script_rs::editor::EditorGizmoDrawer {
                component: #component_id,
                type_name: ::core::module_path!(),
                method: #method,
                selected: #selected,
                not_selected: #not_selected,
            })
        });
        let signature = quote! {
            fn(
                ::acacia_script_rs::editor::GizmoTarget<'_, #component>,
                ::acacia_script_rs::editor::GizmoType,
            )
        };
        let ident = &function.sig.ident;
        let callback = quote! {
            const _: () = {
                #[::acacia_script_rs::editor::linkme::distributed_slice(::acacia_script_rs::editor::EDITOR_GIZMO_CALLBACKS)]
                #[linkme(crate = ::acacia_script_rs::editor::linkme)]
                static CALLBACK: ::acacia_script_rs::editor::EditorGizmoCallback = ::acacia_script_rs::editor::EditorGizmoCallback {
                    plugin: ::core::env!("CARGO_CRATE_NAME"),
                    type_name: ::core::module_path!(),
                    method: #method,
                    invoke: |input, kind| #ident(::acacia_script_rs::editor::GizmoTarget::from_input(input), kind),
                };
            };
        };
        Ok((signature, quote!(#declarations #callback)))
    })
}

/// Expand `#[shortcut("command.id", "Chord", context = "window.id")]`: the
/// command, named after the function, and the chord that invokes it, as the
/// C# `[Shortcut]` lowers.
pub fn shortcut(attr: TokenStream, item: TokenStream) -> TokenStream {
    const LABEL: &str = "#[shortcut]";
    const USAGE: &str = "#[shortcut] takes a command id and a chord, then an optional \
                         `context = \"<window id>\"`, as in #[shortcut(\"acme.next\", \"Tab\")]";
    let call_site = attr.clone();
    expand(LABEL, attr, item, Signature::Plain, |args, function| {
        let mut args = args.into_iter();
        let mut text = || match args.next() {
            Some(Expr::Lit(ExprLit {
                lit: Lit::Str(text),
                ..
            })) if !text.value().trim().is_empty() => Ok(text.value()),
            Some(other) => Err(syn::Error::new_spanned(other, USAGE)),
            None => Err(syn::Error::new_spanned(&call_site, USAGE)),
        };
        let command_id = text()?;
        let chord = text()?;
        let mut context = None;
        for arg in args {
            match named_argument(&arg) {
                Some((name, value)) if name == "context" && context.is_none() => {
                    context = Some(string_value("context", value)?)
                }
                _ => return Err(syn::Error::new_spanned(arg, USAGE)),
            }
        }
        let context = match context {
            Some(window) => quote! { ::core::option::Option::Some(#window) },
            None => quote! { ::core::option::Option::None },
        };
        let display_name = function.sig.ident.to_string();
        let command = declaration(quote! {
            Command(::acacia_script_rs::editor::EditorCommand {
                id: #command_id,
                display_name: #display_name,
                category: "Shortcuts",
                description: "",
            })
        });
        let shortcut = declaration(quote! {
            Shortcut(::acacia_script_rs::editor::EditorShortcut {
                command_id: #command_id,
                shortcut: #chord,
                context: #context,
            })
        });
        let callback = command_callback(&command_id, &function.sig.ident);
        Ok((quote!(fn()), quote! { #command #shortcut #callback }))
    })
}

fn command_callback(id: &str, ident: &syn::Ident) -> TokenStream {
    callback(
        "command",
        quote!(""),
        id,
        quote!(|_| {
            #ident();
            ::core::result::Result::Ok(::core::default::Default::default())
        }),
        0,
    )
}

/// Parse the arguments and the function, check its shape, and emit it beside
/// `declarations` in an anonymous const. A `plain` function takes nothing and
/// returns nothing. `declarations` also returns the function pointer type the
/// function must coerce to, which checks its parameters.
fn expand(
    label: &str,
    attr: TokenStream,
    item: TokenStream,
    shape: Signature,
    declarations: impl FnOnce(Args, &syn::ItemFn) -> syn::Result<(TokenStream, TokenStream)>,
) -> TokenStream {
    let expanded = syn::parse2::<syn::ItemFn>(item.clone()).and_then(|function| {
        check_signature(label, &function.sig, shape)?;
        let args = Args::parse_terminated.parse2(attr)?;
        let (signature, declarations) = declarations(args, &function)?;
        let ident = &function.sig.ident;
        Ok(quote! {
            #function

            const _: () = {
                const _: #signature = #ident;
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
    declaration_with(kind, quote!())
}

pub(crate) fn declaration_with(kind: TokenStream, factory: TokenStream) -> TokenStream {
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
            #factory
        };
    }
}

pub(crate) fn callback(
    kind: &str,
    type_name: TokenStream,
    method: &str,
    invoke: TokenStream,
    order: i32,
) -> TokenStream {
    quote! {
        const _: () = {
            #[::acacia_script_rs::editor::linkme::distributed_slice(
                ::acacia_script_rs::editor::EDITOR_CALLBACKS
            )]
            #[linkme(crate = ::acacia_script_rs::editor::linkme)]
            static __ACACIA_EDITOR_CALLBACK: ::acacia_script_rs::editor::EditorCallback =
                ::acacia_script_rs::editor::EditorCallback {
                    plugin: ::core::env!("CARGO_CRATE_NAME"),
                    order: #order,
                    kind: #kind,
                    type_name: #type_name,
                    method: #method,
                    invoke: #invoke,
                };
        };
    }
}

fn check_signature(label: &str, sig: &syn::Signature, shape: Signature) -> syn::Result<()> {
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
    let menu_bool = matches!(shape, Signature::Menu)
        && matches!(&sig.output, syn::ReturnType::Type(_, ty)
            if matches!(ty.as_ref(), syn::Type::Path(path) if path.path.is_ident("bool")));
    let plain = !matches!(shape, Signature::Gizmo);
    if plain && (!sig.inputs.is_empty() || !(unit_return || menu_bool) || sig.asyncness.is_some()) {
        return Err(syn::Error::new_spanned(
            sig,
            format!("{label} function `{name}` must take no parameters and return nothing"),
        ));
    }
    if !plain && (!unit_return || sig.asyncness.is_some()) {
        return Err(syn::Error::new_spanned(
            sig,
            format!("{label} function `{name}` must not be async and must return nothing"),
        ));
    }
    Ok(())
}

/// The name and value of a `name = <expr>` argument.
pub(crate) fn named_argument(arg: &Expr) -> Option<(&syn::Ident, &Expr)> {
    match arg {
        Expr::Assign(assign) => match assign.left.as_ref() {
            Expr::Path(path) => path
                .path
                .get_ident()
                .map(|name| (name, assign.right.as_ref())),
            _ => None,
        },
        _ => None,
    }
}

pub(crate) fn string_value(name: &str, expr: &Expr) -> syn::Result<String> {
    match expr {
        Expr::Lit(ExprLit {
            lit: Lit::Str(text),
            ..
        }) if !text.value().trim().is_empty() => Ok(text.value()),
        _ => Err(syn::Error::new_spanned(
            expr,
            format!("`{name}` takes a non-empty string literal"),
        )),
    }
}

pub(crate) fn order_value(expr: &Expr) -> syn::Result<i32> {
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
