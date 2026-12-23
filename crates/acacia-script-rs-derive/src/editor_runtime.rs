use proc_macro2::TokenStream;
use quote::quote;
use syn::{Expr, ItemImpl, parse::Parser};

use crate::editor::{Args, declaration, named_argument, string_value};
use crate::paths::{EDITOR_API, PLUGIN_API, SCRIPT_API};
use crate::syn_ext::{expand_keeping_item, non_empty_trimmed_str_lit, order_value, parse_concrete_impl};

pub fn tool(attr: TokenStream, item: TokenStream) -> TokenStream {
    expand_keeping_item(&item, || {
        let registration = tool_registration(attr, &item)?;
        Ok(quote!(#item #registration))
    })
}

pub(crate) fn implementation(item: &TokenStream, expected: &str) -> syn::Result<ItemImpl> {
    parse_concrete_impl(
        item,
        expected,
        &format!("This attribute belongs on a non-generic impl {expected} for Type"),
    )
}

fn tool_registration(attr: TokenStream, item: &TokenStream) -> syn::Result<TokenStream> {
    let input = implementation(item, "EditorTool")?;
    let ty = &input.self_ty;
    let mut args = Args::parse_terminated.parse2(attr.clone())?.into_iter();
    let id = match args.next().as_ref().and_then(non_empty_trimmed_str_lit) {
        Some(id) => id,
        _ => {
            return Err(syn::Error::new_spanned(
                attr.clone(),
                "#[editor_tool] needs a nonempty tool id, then icon = \"assets/...\" or \"package://<package>/...\"",
            ));
        }
    };
    if matches!(id.value().as_str(), "select" | "move" | "rotate" | "scale") {
        return Err(syn::Error::new_spanned(id, "Built-in tool ids cannot be redeclared"));
    }
    let (mut name, mut icon, mut order, mut component, mut dimensions) = (None, None, None, None, None);
    for arg in args {
        match named_argument(&arg) {
            Some((key, value)) if key == "name" && name.is_none() => name = Some(string_value("name", value)?),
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
            Some((key, value)) if key == "order" && order.is_none() => order = Some(order_value(value)?),
            Some((key, value)) if key == "component_target" && component.is_none() => {
                component = Some(string_value("component_target", value)?)
            }
            Some((key, Expr::Array(array))) if key == "dimensions" && dimensions.is_none() => {
                let mut values = Vec::new();
                for value in &array.elems {
                    let text = string_value("dimensions", value)?;
                    if !acacia_script_manifest::editor::EDITOR_DIMENSIONS.contains(&text.as_str()) {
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
    let icon = icon.ok_or_else(|| syn::Error::new_spanned(&attr, "An editor tool needs icon = \"assets/...\""))?;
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
        Tool(#SCRIPT_API::EditorToolDescriptor {
            id: #id, display_name: #name, dimensions: &[#(#dimensions),*],
            icon: #icon, order: #order, component_target: #component,
        })
    });
    Ok(quote! {
        #data
        impl #EDITOR_API::DeclaredEditorTool for #ty { const ID: &'static str = #id; }
        const _: () = {
            #[#EDITOR_API::linkme::distributed_slice(#EDITOR_API::EDITOR_TOOL_FACTORIES)]
            #[linkme(crate = #EDITOR_API::linkme)]
            static FACTORY: #EDITOR_API::ToolFactory = #EDITOR_API::ToolFactory {
                id: #id, plugin: ::core::env!("CARGO_CRATE_NAME"),
                type_name: ::core::concat!(::core::module_path!(), "::", ::core::stringify!(#ty)),
                create: || ::std::boxed::Box::new(<#ty as ::core::default::Default>::default()),
            };
        };
    })
}

pub fn graph_schema(attr: TokenStream, item: TokenStream) -> TokenStream {
    expand_keeping_item(&item, || {
        let registration = graph_domain_registration(
            attr,
            &item,
            GraphDomainSpec {
                trait_name: "GraphSchemaProvider",
                usage_error: "#[graph_schema] takes the graph domain's descriptor key, as in #[graph_schema(\"acacia.shader\")]",
                decl_variant: quote!(GraphSchema),
                decl_struct: quote!(EditorGraphSchema),
                slice_name: quote!(EDITOR_GRAPH_SCHEMAS),
                factory_name: quote!(GraphSchemaFactory),
            },
        )?;
        Ok(quote!(#item #registration))
    })
}

pub fn graph_live_adapter(attr: TokenStream, item: TokenStream) -> TokenStream {
    expand_keeping_item(&item, || {
        let registration = graph_domain_registration(
            attr,
            &item,
            GraphDomainSpec {
                trait_name: "GraphLiveAdapter",
                usage_error: concat!(
                    "#[graph_live_adapter] takes the graph domain's descriptor key, ",
                    "as in #[graph_live_adapter(\"acacia.shader\")]",
                ),
                decl_variant: quote!(GraphLiveAdapter),
                decl_struct: quote!(EditorGraphLiveAdapter),
                slice_name: quote!(EDITOR_GRAPH_LIVE_ADAPTERS),
                factory_name: quote!(GraphLiveAdapterFactory),
            },
        )?;
        Ok(quote!(#item #registration))
    })
}

pub fn graph_node_preview_provider(attr: TokenStream, item: TokenStream) -> TokenStream {
    expand_keeping_item(&item, || {
        let registration = graph_domain_registration(
            attr,
            &item,
            GraphDomainSpec {
                trait_name: "GraphNodePreviewProvider",
                usage_error: concat!(
                    "#[graph_node_preview_provider] takes the graph domain's descriptor key, ",
                    "as in #[graph_node_preview_provider(\"acacia.shader\")]",
                ),
                decl_variant: quote!(GraphNodePreviewProvider),
                decl_struct: quote!(EditorGraphNodePreviewProvider),
                slice_name: quote!(EDITOR_GRAPH_NODE_PREVIEW_PROVIDERS),
                factory_name: quote!(GraphNodePreviewProviderFactory),
            },
        )?;
        Ok(quote!(#item #registration))
    })
}

struct GraphDomainSpec {
    trait_name: &'static str,
    usage_error: &'static str,
    decl_variant: TokenStream,
    decl_struct: TokenStream,
    slice_name: TokenStream,
    factory_name: TokenStream,
}

fn graph_domain_registration(attr: TokenStream, item: &TokenStream, spec: GraphDomainSpec) -> syn::Result<TokenStream> {
    let input = implementation(item, spec.trait_name)?;
    let ty = &input.self_ty;
    let mut args = Args::parse_terminated.parse2(attr.clone())?.into_iter();
    let domain = match (args.next().as_ref().and_then(non_empty_trimmed_str_lit), args.next()) {
        (Some(domain), None) => domain,
        _ => return Err(syn::Error::new_spanned(attr, spec.usage_error)),
    };
    let decl_variant = spec.decl_variant;
    let decl_struct = spec.decl_struct;
    let slice_name = spec.slice_name;
    let factory_name = spec.factory_name;
    Ok(quote! {
        const _: () = {
            #[#EDITOR_API::linkme::distributed_slice(#EDITOR_API::EDITOR_DECLARATIONS)]
            #[linkme(crate = #EDITOR_API::linkme)]
            static DECLARATION: #EDITOR_API::EditorDeclaration = #EDITOR_API::EditorDeclaration {
                plugin: ::core::env!("CARGO_CRATE_NAME"),
                kind: #EDITOR_API::EditorDeclarationKind::#decl_variant(#EDITOR_API::#decl_struct { domain: #domain }),
            };
        };
        const _: () = {
            #[#EDITOR_API::linkme::distributed_slice(#EDITOR_API::#slice_name)]
            #[linkme(crate = #EDITOR_API::linkme)]
            static FACTORY: #EDITOR_API::#factory_name = #EDITOR_API::#factory_name {
                domain: #domain, plugin: ::core::env!("CARGO_CRATE_NAME"),
                create: || ::std::boxed::Box::new(<#ty as ::core::default::Default>::default()),
            };
        };
    })
}

pub fn asset_preview_provider(attr: TokenStream, item: TokenStream) -> TokenStream {
    expand_keeping_item(&item, || {
        let registration = preview_provider_registration(attr, &item)?;
        Ok(quote!(#item #registration))
    })
}

fn preview_provider_registration(attr: TokenStream, item: &TokenStream) -> syn::Result<TokenStream> {
    let input = implementation(item, "AssetPreviewProvider")?;
    let ty = &input.self_ty;
    let mut args = Args::parse_terminated.parse2(attr.clone())?.into_iter();
    let id = match args.next().as_ref().and_then(non_empty_trimmed_str_lit) {
        Some(id) => id,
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
            Some((key, value)) if key == "name" && name.is_none() => name = Some(string_value("name", value)?),
            Some((key, value)) if key == "order" && order.is_none() => order = Some(order_value(value)?),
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
        AssetPreviewProvider(#SCRIPT_API::EditorAssetPreviewProvider {
            id: #id, display_name: #name, extensions: &[#(#extensions),*],
            data_types: &[#(#data_types),*], order: #order,
        })
    });
    Ok(quote! {
        #data
        const _: () = {
            #[#EDITOR_API::linkme::distributed_slice(#EDITOR_API::EDITOR_ASSET_PREVIEW_FACTORIES)]
            #[linkme(crate = #EDITOR_API::linkme)]
            static FACTORY: #EDITOR_API::AssetPreviewFactory = #EDITOR_API::AssetPreviewFactory {
                id: #id, plugin: ::core::env!("CARGO_CRATE_NAME"),
                create: || ::std::boxed::Box::new(<#ty as ::core::default::Default>::default()),
            };
        };
    })
}

pub fn processor(trait_name: &str, attr: TokenStream, item: TokenStream) -> TokenStream {
    expand_keeping_item(&item, || {
        let input = implementation(&item, trait_name)?;
        let ty = &input.self_ty;
        let mut order = None;
        for arg in Args::parse_terminated.parse2(attr)? {
            match named_argument(&arg) {
                Some((key, value)) if key == "order" && order.is_none() => order = Some(order_value(value)?),
                _ => {
                    return Err(syn::Error::new_spanned(arg, "A processor takes only order = <integer>"));
                }
            }
        }
        let order = order.unwrap_or(0);
        let type_name = quote!(::core::concat!(::core::module_path!(), "::", ::core::stringify!(#ty)));
        let thunks = if trait_name == "BuildProcessor" {
            vec![
                ("buildPreprocess", "preprocess", quote!(run_preprocessor)),
                ("buildPostprocess", "postprocess", quote!(run_postprocessor)),
            ]
        } else {
            vec![("assetPostprocess", "assets", quote!(run_asset_postprocessor))]
        };
        let callbacks: Vec<_> = thunks
            .into_iter()
            .map(|(kind, method, invoke)| {
                crate::editor::callback(
                    kind,
                    type_name.clone(),
                    method,
                    quote!(|arguments| {
                        #EDITOR_API::#invoke::<#ty>(arguments)
                            .map_err(|error| error.to_string())
                    }),
                    order,
                )
            })
            .collect();
        let data = declaration(if trait_name == "BuildProcessor" {
            quote!(BuildProcessor(#SCRIPT_API::EditorBuildProcessor { type_name: #type_name }))
        } else {
            quote!(AssetPostprocessor(#SCRIPT_API::EditorAssetPostprocessor {
                type_name: #type_name
            }))
        });
        Ok(quote!(#item #data #(#callbacks)*))
    })
}

/// `#[asset_importer]`: the importer manifest symbol over a
/// `NativeImporterExport` of the type, and the plugin export, named after the
/// crate, that lists it.
pub fn importer(attr: TokenStream, item: TokenStream) -> TokenStream {
    expand_keeping_item(&item, || {
        if !attr.is_empty() {
            return Err(syn::Error::new_spanned(
                attr,
                "#[asset_importer] takes no arguments: the declaration comes from metadata() and settings_schema()",
            ));
        }
        let input = implementation(&item, "Importer")?;
        let ty = &input.self_ty;
        Ok(quote! {
            #item
            const _: () = {
                static IMPORTER: #PLUGIN_API::NativeImporterExport<#ty> = #PLUGIN_API::NativeImporterExport::new();

                #[unsafe(no_mangle)]
                pub extern "C-unwind" fn _acacia_importers() -> #PLUGIN_API::NativeImporterManifest {
                    IMPORTER.manifest()
                }

                #PLUGIN_API::export_plugin! {
                    name: ::core::env!("CARGO_CRATE_NAME"),
                    version: ::core::env!("CARGO_PKG_VERSION"),
                    exports: [_acacia_importers],
                }
            };
        })
    })
}

#[cfg(test)]
#[path = "tests/editor_runtime.rs"]
mod tests;
