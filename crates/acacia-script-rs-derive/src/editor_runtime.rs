use proc_macro2::TokenStream;
use quote::quote;
use syn::{Expr, ExprLit, ItemImpl, Lit, parse::Parser};

use crate::editor::{Args, declaration, named_argument, order_value, string_value};

pub fn tool(attr: TokenStream, item: TokenStream) -> TokenStream {
    let result = tool_registration(attr, &item);
    match result {
        Ok(registration) => quote!(#item #registration),
        Err(error) => {
            let error = error.to_compile_error();
            quote!(#error #item)
        }
    }
}

pub(crate) fn implementation(item: &TokenStream, expected: &str) -> syn::Result<ItemImpl> {
    let input: ItemImpl = syn::parse2(item.clone())?;
    if !input.generics.params.is_empty() || input.generics.where_clause.is_some() {
        return Err(syn::Error::new_spanned(
            &input.generics,
            "Editor extensions must not be generic",
        ));
    }
    if !input.trait_.as_ref().is_some_and(|(path, _)| {
        path.segments
            .last()
            .is_some_and(|part| part.ident == expected)
    }) {
        return Err(syn::Error::new_spanned(
            &input.self_ty,
            format!("This attribute belongs on an impl {expected} for Type"),
        ));
    }
    Ok(input)
}

fn tool_registration(attr: TokenStream, item: &TokenStream) -> syn::Result<TokenStream> {
    let input = implementation(item, "EditorTool")?;
    let ty = &input.self_ty;
    let mut args = Args::parse_terminated.parse2(attr.clone())?.into_iter();
    let id = match args.next() {
        Some(Expr::Lit(ExprLit {
            lit: Lit::Str(id), ..
        })) if !id.value().trim().is_empty() && id.value().trim() == id.value() => id,
        _ => {
            return Err(syn::Error::new_spanned(
                attr.clone(),
                "#[editor_tool] needs a nonempty tool id, then icon = \"assets/...\" or \"package://<package>/...\"",
            ));
        }
    };
    if matches!(id.value().as_str(), "select" | "move" | "rotate" | "scale") {
        return Err(syn::Error::new_spanned(
            id,
            "Built-in tool ids cannot be redeclared",
        ));
    }
    let (mut name, mut icon, mut order, mut component, mut dimensions) =
        (None, None, None, None, None);
    for arg in args {
        match named_argument(&arg) {
            Some((key, value)) if key == "name" && name.is_none() => {
                name = Some(string_value("name", value)?)
            }
            Some((key, value)) if key == "icon" && icon.is_none() => {
                let value = string_value("icon", value)?;
                if let Some(error) = acacia_script_manifest::editor::tool_icon_error(&value) {
                    return Err(syn::Error::new_spanned(
                        arg,
                        format!("Tool icon is not a project or package asset path: {error}"),
                    ));
                }
                icon = Some(value);
            }
            Some((key, value)) if key == "order" && order.is_none() => {
                order = Some(order_value(value)?)
            }
            Some((key, value)) if key == "component_target" && component.is_none() => {
                component = Some(string_value("component_target", value)?)
            }
            Some((key, Expr::Array(array))) if key == "dimensions" && dimensions.is_none() => {
                let mut values = Vec::new();
                for value in &array.elems {
                    let text = string_value("dimensions", value)?;
                    if !matches!(text.as_str(), "general" | "2d" | "3d") {
                        return Err(syn::Error::new_spanned(
                            value,
                            "Tool dimensions must be general, 2d or 3d",
                        ));
                    }
                    if !values.contains(&text) {
                        values.push(text);
                    }
                }
                dimensions = Some(values);
            }
            _ => {
                return Err(syn::Error::new_spanned(
                    arg,
                    "Expected name, icon, order, component_target or dimensions",
                ));
            }
        }
    }
    let icon = icon.ok_or_else(|| {
        syn::Error::new_spanned(&attr, "An editor tool needs icon = \"assets/...\"")
    })?;
    let name = name.unwrap_or_else(|| match ty.as_ref() {
        syn::Type::Path(path) => path.path.segments.last().unwrap().ident.to_string(),
        _ => quote!(#ty).to_string(),
    });
    let order = order.unwrap_or(0);
    let dimensions = dimensions.unwrap_or_else(|| vec!["general".into(), "2d".into(), "3d".into()]);
    let component = match component {
        Some(component) => quote!(::core::option::Option::Some(#component)),
        None => quote!(::core::option::Option::None),
    };
    let data = declaration(quote! {
        Tool(::acacia_script_rs::editor::EditorTool {
            id: #id, display_name: #name, dimensions: &[#(#dimensions),*],
            icon: #icon, order: #order, component_target: #component,
        })
    });
    Ok(quote! {
        #data
        impl ::acacia_editor_rs::DeclaredEditorTool for #ty { const ID: &'static str = #id; }
        const _: () = {
            #[::acacia_script_rs::editor::linkme::distributed_slice(::acacia_editor_rs::__private::EDITOR_TOOL_FACTORIES)]
            #[linkme(crate = ::acacia_script_rs::editor::linkme)]
            static FACTORY: ::acacia_editor_rs::__private::ToolFactory = ::acacia_editor_rs::__private::ToolFactory {
                id: #id, plugin: ::core::env!("CARGO_CRATE_NAME"),
                type_name: ::core::concat!(::core::module_path!(), "::", ::core::stringify!(#ty)),
                create: || ::std::boxed::Box::new(<#ty as ::core::default::Default>::default()),
            };
        };
    })
}

pub fn graph_schema(attr: TokenStream, item: TokenStream) -> TokenStream {
    match graph_schema_registration(attr, &item) {
        Ok(registration) => quote!(#item #registration),
        Err(error) => {
            let error = error.to_compile_error();
            quote!(#error #item)
        }
    }
}

fn graph_schema_registration(attr: TokenStream, item: &TokenStream) -> syn::Result<TokenStream> {
    let input = implementation(item, "GraphSchemaProvider")?;
    let ty = &input.self_ty;
    let mut args = Args::parse_terminated.parse2(attr.clone())?.into_iter();
    let domain = match (args.next(), args.next()) {
        (
            Some(Expr::Lit(ExprLit {
                lit: Lit::Str(domain),
                ..
            })),
            None,
        ) if !domain.value().trim().is_empty() && domain.value().trim() == domain.value() => domain,
        _ => {
            return Err(syn::Error::new_spanned(
                attr,
                "#[graph_schema] takes the graph domain's descriptor key, as in #[graph_schema(\"acacia.shader\")]",
            ));
        }
    };
    let data = declaration(quote! {
        GraphSchema(::acacia_script_rs::editor::EditorGraphSchema { domain: #domain })
    });
    Ok(quote! {
        #data
        const _: () = {
            #[::acacia_script_rs::editor::linkme::distributed_slice(::acacia_editor_rs::__private::EDITOR_GRAPH_SCHEMAS)]
            #[linkme(crate = ::acacia_script_rs::editor::linkme)]
            static FACTORY: ::acacia_editor_rs::__private::GraphSchemaFactory = ::acacia_editor_rs::__private::GraphSchemaFactory {
                domain: #domain, plugin: ::core::env!("CARGO_CRATE_NAME"),
                create: || ::std::boxed::Box::new(<#ty as ::core::default::Default>::default()),
            };
        };
    })
}

pub fn asset_preview_provider(attr: TokenStream, item: TokenStream) -> TokenStream {
    match preview_provider_registration(attr, &item) {
        Ok(registration) => quote!(#item #registration),
        Err(error) => {
            let error = error.to_compile_error();
            quote!(#error #item)
        }
    }
}

fn preview_provider_registration(
    attr: TokenStream,
    item: &TokenStream,
) -> syn::Result<TokenStream> {
    let input = implementation(item, "AssetPreviewProvider")?;
    let ty = &input.self_ty;
    let mut args = Args::parse_terminated.parse2(attr.clone())?.into_iter();
    let id = match args.next() {
        Some(Expr::Lit(ExprLit {
            lit: Lit::Str(id), ..
        })) if !id.value().trim().is_empty() && id.value().trim() == id.value() => id,
        _ => {
            return Err(syn::Error::new_spanned(
                attr,
                "#[asset_preview_provider] needs a nonempty provider id, then data_types = [...] or extensions = [...]",
            ));
        }
    };
    let (mut name, mut data_types, mut extensions, mut order) = (None, None, None, None);
    for arg in args {
        match named_argument(&arg) {
            Some((key, value)) if key == "name" && name.is_none() => {
                name = Some(string_value("name", value)?)
            }
            Some((key, value)) if key == "order" && order.is_none() => {
                order = Some(order_value(value)?)
            }
            Some((key, Expr::Array(array))) if key == "data_types" && data_types.is_none() => {
                let mut values = Vec::new();
                for value in &array.elems {
                    let text = string_value("data_types", value)?;
                    if text.trim() != text {
                        return Err(syn::Error::new_spanned(
                            value,
                            "An asset preview data type must not have surrounding whitespace",
                        ));
                    }
                    values.push(text);
                }
                data_types = Some(values);
            }
            Some((key, Expr::Array(array))) if key == "extensions" && extensions.is_none() => {
                let mut values = Vec::new();
                for value in &array.elems {
                    let text = string_value("extensions", value)?;
                    if text.len() < 2 || !text.starts_with('.') {
                        return Err(syn::Error::new_spanned(
                            value,
                            "An asset preview extension must start with '.'",
                        ));
                    }
                    values.push(text);
                }
                extensions = Some(values);
            }
            _ => {
                return Err(syn::Error::new_spanned(
                    arg,
                    "Expected name, data_types, extensions or order",
                ));
            }
        }
    }
    let data_types = data_types.unwrap_or_default();
    let extensions = extensions.unwrap_or_default();
    if data_types.is_empty() && extensions.is_empty() {
        return Err(syn::Error::new_spanned(
            id,
            "An asset preview provider that names no data type and no extension previews nothing",
        ));
    }
    let name = name.unwrap_or_else(|| match ty.as_ref() {
        syn::Type::Path(path) => path.path.segments.last().unwrap().ident.to_string(),
        _ => quote!(#ty).to_string(),
    });
    let order = order.unwrap_or(0);
    let data = declaration(quote! {
        AssetPreviewProvider(::acacia_script_rs::editor::EditorAssetPreviewProvider {
            id: #id, display_name: #name, extensions: &[#(#extensions),*],
            data_types: &[#(#data_types),*], order: #order,
        })
    });
    Ok(quote! {
        #data
        const _: () = {
            #[::acacia_script_rs::editor::linkme::distributed_slice(::acacia_editor_rs::__private::EDITOR_ASSET_PREVIEW_FACTORIES)]
            #[linkme(crate = ::acacia_script_rs::editor::linkme)]
            static FACTORY: ::acacia_editor_rs::__private::AssetPreviewFactory = ::acacia_editor_rs::__private::AssetPreviewFactory {
                id: #id, plugin: ::core::env!("CARGO_CRATE_NAME"),
                create: || ::std::boxed::Box::new(<#ty as ::core::default::Default>::default()),
            };
        };
    })
}

pub fn processor(trait_name: &str, attr: TokenStream, item: TokenStream) -> TokenStream {
    let expanded = (|| {
        let input = implementation(&item, trait_name)?;
        let ty = &input.self_ty;
        let mut order = None;
        for arg in Args::parse_terminated.parse2(attr)? {
            match named_argument(&arg) {
                Some((key, value)) if key == "order" && order.is_none() => {
                    order = Some(order_value(value)?)
                }
                _ => {
                    return Err(syn::Error::new_spanned(
                        arg,
                        "A processor takes only order = <integer>",
                    ));
                }
            }
        }
        let order = order.unwrap_or(0);
        let type_name = quote!(::core::concat!(
            ::core::module_path!(),
            "::",
            ::core::stringify!(#ty)
        ));
        let thunks = if trait_name == "BuildProcessor" {
            vec![
                ("buildPreprocess", "preprocess", quote!(run_preprocessor)),
                ("buildPostprocess", "postprocess", quote!(run_postprocessor)),
            ]
        } else {
            vec![(
                "assetPostprocess",
                "assets",
                quote!(run_asset_postprocessor),
            )]
        };
        let callbacks: Vec<_> = thunks
            .into_iter()
            .map(|(kind, method, invoke)| {
                crate::editor::callback(
                    kind,
                    type_name.clone(),
                    method,
                    quote!(|arguments| ::acacia_editor_rs::__private::#invoke::<#ty>(arguments)),
                    order,
                )
            })
            .collect();
        let data = declaration(if trait_name == "BuildProcessor" {
            quote!(BuildProcessor(::acacia_script_rs::editor::EditorBuildProcessor { type_name: #type_name }))
        } else {
            quote!(AssetPostprocessor(::acacia_script_rs::editor::EditorAssetPostprocessor { type_name: #type_name }))
        });
        Ok::<_, syn::Error>(quote!(#data #(#callbacks)*))
    })();
    match expanded {
        Ok(registration) => quote!(#item #registration),
        Err(error) => {
            let error = error.to_compile_error();
            quote!(#error #item)
        }
    }
}
