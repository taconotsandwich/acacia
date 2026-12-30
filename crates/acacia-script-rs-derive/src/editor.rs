//! The editor declaration attributes: the code and play-mode hooks,
//! `#[menu_item]`, `#[shortcut]` and `#[draw_gizmo]`.
//!
//! Attributes emit one declaration and its executable registration. Function
//! pointers stay in the binary that links the crate; the editor reads only
//! the declarations, as JSON.

use crate::paths::{EDITOR_API, SCRIPT_API};
use proc_macro2::TokenStream;
use quote::quote;
use syn::parse::Parser;
use syn::punctuated::Punctuated;
use syn::{Expr, ExprLit, Lit, Token};

pub(crate) type Args = Punctuated<Expr, Token![,]>;

#[derive(Clone, Copy)]
enum Signature {
    Plain,
    LoadHook,
    UnloadHook,
    Gizmo,
    Menu,
}

/// Expand a hook attribute: `label` is how errors spell it, `kind` the
/// document's camelCase hook kind.
pub fn hook(label: &str, kind: &str, attr: TokenStream, item: TokenStream) -> TokenStream {
    let shape = match kind {
        "codeLoaded" | "codeInitializing" => Signature::LoadHook,
        "codeDeinitializing" | "codeUnloading" => Signature::UnloadHook,
        _ => Signature::Plain,
    };
    expand(label, attr, item, shape, |args, function| {
        let mut order = None;
        for arg in args {
            match named_argument(&arg) {
                Some((name, value)) if name == "order" && order.is_none() => {
                    order = Some(crate::syn_ext::order_value(value)?)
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
        let (signature, invoke) = if function.sig.inputs.is_empty() {
            (
                quote!(fn()),
                quote!(|_| {
                    #ident();
                    ::core::result::Result::Ok(::core::default::Default::default())
                }),
            )
        } else {
            match shape {
                Signature::LoadHook => (
                    quote!(fn(#EDITOR_API::CodeLoadReason)),
                    quote!(|arg| {
                        let reason = #EDITOR_API::parse_code_load_reason(arg)?;
                        #ident(reason);
                        ::core::result::Result::Ok(::core::default::Default::default())
                    }),
                ),
                Signature::UnloadHook => (
                    quote!(fn(#EDITOR_API::CodeUnloadReason)),
                    quote!(|arg| {
                        let reason = #EDITOR_API::parse_code_unload_reason(arg)?;
                        #ident(reason);
                        ::core::result::Result::Ok(::core::default::Default::default())
                    }),
                ),
                Signature::Plain | Signature::Gizmo | Signature::Menu => unreachable!(),
            }
        };
        let callback = callback(kind, quote!(::core::module_path!()), &method, invoke, order);
        let declaration = declaration(quote! {
            Hook(#SCRIPT_API::EditorHook {
                kind: #kind,
                type_name: ::core::module_path!(),
                method: #method,
                order: #order,
            })
        });
        Ok((signature, quote!(#declaration #callback)))
    })
}

/// Expand `#[menu_item("Menu/Item", order = n, shortcut = "Ctrl+B")]`: a
/// command named after the path and the entry that invokes it, as the C#
/// `[MenuItem]` lowers. Under `Assets/` the entry is an asset action for any
/// asset, under `Create/` a create-menu entry taking optional `dimension` and
/// `components` (which name what the command needs and hide the entry without
/// it; the function itself creates the node); elsewhere a menu item.
pub fn menu_item(attr: TokenStream, item: TokenStream) -> TokenStream {
    const LABEL: &str = "#[menu_item]";
    const USAGE: &str = "#[menu_item] takes a menu path, optional `order = <integer>`, \
                         `shortcut = \"<chord>\"`, `validate = <bool>`, and on `Create/...` items \
                         optional `dimension = \"general\"|\"2d\"|\"3d\"` and `components = [\"...\"]`";
    let call_site = attr.clone();
    expand(LABEL, attr, item, Signature::Menu, |args, function| {
        let mut args = args.into_iter();
        let path = match args.next() {
            Some(Expr::Lit(ExprLit {
                lit: Lit::Str(path), ..
            })) => path,
            Some(other) => return Err(syn::Error::new_spanned(other, USAGE)),
            None => return Err(syn::Error::new_spanned(call_site, USAGE)),
        };
        let mut order = None;
        let mut shortcut = None;
        let mut validate = None;
        let mut dimension = None;
        let mut components = None;
        for arg in args {
            match named_argument(&arg) {
                Some((name, value)) if name == "order" && order.is_none() => {
                    order = Some(crate::syn_ext::order_value(value)?)
                }
                Some((name, value)) if name == "shortcut" && shortcut.is_none() => {
                    shortcut = Some(string_value("shortcut", value)?)
                }
                Some((
                    name,
                    Expr::Lit(ExprLit {
                        lit: Lit::Bool(value), ..
                    }),
                )) if name == "validate" && validate.is_none() => {
                    validate = Some(value.value);
                }
                Some((name, value)) if name == "dimension" && dimension.is_none() => {
                    let text = string_value("dimension", value)?;
                    if !acacia_script_manifest::editor::EDITOR_DIMENSIONS.contains(&text.as_str()) {
                        return Err(syn::Error::new_spanned(
                            value,
                            "`dimension` must be \"general\", \"2d\", or \"3d\"",
                        ));
                    }
                    dimension = Some((text, value.clone()));
                }
                Some((name, Expr::Array(array))) if name == "components" && components.is_none() => {
                    let mut values = Vec::new();
                    for elem in &array.elems {
                        values.push(string_value("components", elem)?);
                    }
                    components = Some((values, arg.clone()));
                }
                Some((name, value)) if name == "components" && components.is_none() => {
                    return Err(syn::Error::new_spanned(
                        value,
                        "`components` takes an array of non-empty string literals",
                    ));
                }
                _ => return Err(syn::Error::new_spanned(arg, USAGE)),
            }
        }
        let order = order.unwrap_or(0);
        let value = path.value();
        if let Some(error) = acacia_script_manifest::editor::menu_item_path_error(&value) {
            let name = &function.sig.ident;
            return Err(syn::Error::new_spanned(path, format!("{LABEL} on `{name}`: {error}")));
        }
        let segments: Vec<&str> = value.split('/').collect();
        let category = segments[0];
        let command_id = format!("menu:{value}");
        let ident = &function.sig.ident;
        let create_only_arg = dimension
            .as_ref()
            .map(|(_, span)| span)
            .or_else(|| components.as_ref().map(|(_, span)| span));
        if validate.unwrap_or(false) {
            if let Some(span) = create_only_arg {
                return Err(syn::Error::new_spanned(
                    span,
                    "`dimension` and `components` are not allowed on `validate = true` items",
                ));
            }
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
        if category != "Create"
            && let Some(span) = create_only_arg
        {
            return Err(syn::Error::new_spanned(
                span,
                "`dimension` and `components` are only valid on `Create/...` menu items",
            ));
        }
        let dimension_key = dimension.as_ref().map_or("general", |(key, _)| key.as_str());
        let callback = command_callback(&command_id, ident);
        let display_name = segments[segments.len() - 1];
        let command = declaration(quote! {
            Command(#SCRIPT_API::EditorCommand {
                id: #command_id,
                display_name: #display_name,
                category: #category,
                description: "",
            })
        });
        let entry = declaration(match category {
            "Assets" => quote! {
                AssetAction(#SCRIPT_API::EditorAssetAction {
                    id: #command_id,
                    menu_path: #value,
                    display_name: #display_name,
                    extensions: &[],
                    icon_id: "document",
                    order: #order,
                    command_id: ::core::option::Option::Some(#command_id),
                })
            },
            "Create" => {
                let component_entries = components.iter().flat_map(|(list, _)| list.iter()).map(|component| {
                    quote! {
                        #SCRIPT_API::EditorComponentType {
                            stable_id: #component,
                            display_name: #component,
                        }
                    }
                });
                quote! {
                    NodeCreation(#SCRIPT_API::EditorNodeCreation {
                        id: #command_id,
                        menu_path: #value,
                        display_name: #display_name,
                        dimension: #dimension_key,
                        components: &[#(#component_entries),*],
                        icon_id: "document",
                        order: #order,
                        placement: "none",
                        command_id: ::core::option::Option::Some(#command_id),
                    })
                }
            }
            _ => quote! {
                MenuItem(#SCRIPT_API::EditorMenuItem {
                    path: #value,
                    command_id: #command_id,
                    order: #order,
                })
            },
        });
        let shortcut = shortcut.map(|chord| {
            declaration(quote! {
                Shortcut(#SCRIPT_API::EditorShortcut {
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
            GizmoDrawer(#SCRIPT_API::EditorGizmoDrawer {
                component: #component_id,
                type_name: ::core::module_path!(),
                method: #method,
                selected: #selected,
                not_selected: #not_selected,
            })
        });
        let signature = quote! {
            fn(
                #SCRIPT_API::GizmoTarget<'_, #component>,
                #SCRIPT_API::GizmoType,
            )
        };
        let ident = &function.sig.ident;
        let callback = quote! {
            const _: () = {
                #[#SCRIPT_API::linkme::distributed_slice(#SCRIPT_API::EDITOR_GIZMO_CALLBACKS)]
                #[linkme(crate = #SCRIPT_API::linkme)]
                static CALLBACK: #SCRIPT_API::EditorGizmoCallback = #SCRIPT_API::EditorGizmoCallback {
                    plugin: ::core::env!("CARGO_CRATE_NAME"),
                    type_name: ::core::module_path!(),
                    method: #method,
                    invoke: |input, kind| #ident(#SCRIPT_API::GizmoTarget::from_input(input), kind),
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
                lit: Lit::Str(text), ..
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
            Command(#SCRIPT_API::EditorCommand {
                id: #command_id,
                display_name: #display_name,
                category: "Shortcuts",
                description: "",
            })
        });
        let shortcut = declaration(quote! {
            Shortcut(#SCRIPT_API::EditorShortcut {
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
    crate::syn_ext::expand_keeping_item(&item, || {
        let function: syn::ItemFn = syn::parse2(item.clone())?;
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
    })
}

/// One element of the editor declaration slice.
pub(crate) fn declaration(kind: TokenStream) -> TokenStream {
    declaration_with(kind, quote!())
}

pub(crate) fn declaration_with(kind: TokenStream, factory: TokenStream) -> TokenStream {
    quote! {
        const _: () = {
            #[#SCRIPT_API::linkme::distributed_slice(
                #SCRIPT_API::EDITOR_DECLARATIONS
            )]
            #[linkme(crate = #SCRIPT_API::linkme)]
            static __ACACIA_EDITOR_DECLARATION: #SCRIPT_API::EditorDeclaration =
                #SCRIPT_API::EditorDeclaration {
                    plugin: ::core::env!("CARGO_CRATE_NAME"),
                    kind: #SCRIPT_API::EditorDeclarationKind::#kind,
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
            #[#SCRIPT_API::linkme::distributed_slice(
                #SCRIPT_API::EDITOR_CALLBACKS
            )]
            #[linkme(crate = #SCRIPT_API::linkme)]
            static __ACACIA_EDITOR_CALLBACK: #SCRIPT_API::EditorCallback =
                #SCRIPT_API::EditorCallback {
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
    crate::syn_ext::reject_generics(&sig.generics, format!("{label} function `{name}` must not be generic"))?;
    let unit_return = match &sig.output {
        syn::ReturnType::Default => true,
        syn::ReturnType::Type(_, ty) => {
            matches!(ty.as_ref(), syn::Type::Tuple(tuple) if tuple.elems.is_empty())
        }
    };
    let menu_bool = matches!(shape, Signature::Menu)
        && matches!(&sig.output, syn::ReturnType::Type(_, ty)
            if matches!(ty.as_ref(), syn::Type::Path(path) if path.path.is_ident("bool")));
    match shape {
        Signature::Plain | Signature::Menu => {
            if !sig.inputs.is_empty() || !(unit_return || menu_bool) || sig.asyncness.is_some() {
                return Err(syn::Error::new_spanned(
                    sig,
                    format!("{label} function `{name}` must take no parameters and return nothing"),
                ));
            }
        }
        Signature::LoadHook | Signature::UnloadHook => {
            let reason = if matches!(shape, Signature::LoadHook) {
                "CodeLoadReason"
            } else {
                "CodeUnloadReason"
            };
            if sig.inputs.len() > 1 || !unit_return || sig.asyncness.is_some() {
                return Err(syn::Error::new_spanned(
                    sig,
                    format!(
                        "{label} function `{name}` must take no parameters or one {reason} parameter and return nothing"
                    ),
                ));
            }
        }
        Signature::Gizmo => {
            if !unit_return || sig.asyncness.is_some() {
                return Err(syn::Error::new_spanned(
                    sig,
                    format!("{label} function `{name}` must not be async and must return nothing"),
                ));
            }
        }
    }
    Ok(())
}

/// The name and value of a `name = <expr>` argument.
pub(crate) fn named_argument(arg: &Expr) -> Option<(&syn::Ident, &Expr)> {
    match arg {
        Expr::Assign(assign) => match assign.left.as_ref() {
            Expr::Path(path) => path.path.get_ident().map(|name| (name, assign.right.as_ref())),
            _ => None,
        },
        _ => None,
    }
}

pub(crate) fn string_value(name: &str, expr: &Expr) -> syn::Result<String> {
    match expr {
        Expr::Lit(ExprLit {
            lit: Lit::Str(text), ..
        }) if !text.value().trim().is_empty() => Ok(text.value()),
        _ => Err(syn::Error::new_spanned(
            expr,
            format!("`{name}` takes a non-empty string literal"),
        )),
    }
}

#[cfg(test)]
#[path = "tests/editor/mod.rs"]
mod tests;
