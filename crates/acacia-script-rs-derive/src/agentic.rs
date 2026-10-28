use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::{FnArg, ItemFn, Pat, ReturnType, Type, parse::Parser};

pub fn tool(attr: TokenStream, item: TokenStream) -> syn::Result<TokenStream> {
    let args = crate::editor::Args::parse_terminated.parse2(attr)?;
    let mut args = args.iter();
    let name = crate::editor::string_value(
        "tool name",
        args.next().ok_or_else(|| {
            syn::Error::new(
                proc_macro2::Span::call_site(),
                "agentic_tool requires a name",
            )
        })?,
    )?;
    if name.is_empty()
        || name.len() > 160
        || !name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
    {
        return Err(syn::Error::new(
            proc_macro2::Span::call_site(),
            "Invalid agentic tool name",
        ));
    }
    let mut description = None;
    let mut kind = None;
    for arg in args {
        match crate::editor::named_argument(arg) {
            Some((key, value)) if key == "description" && description.is_none() => {
                description = Some(crate::editor::string_value("description", value)?)
            }
            Some((key, value)) if key == "kind" && kind.is_none() => {
                kind = Some(crate::editor::string_value("kind", value)?)
            }
            _ => return Err(syn::Error::new_spanned(arg, "Expected description or kind")),
        }
    }
    let query = match kind.as_deref().unwrap_or("mutation") {
        "query" => true,
        "mutation" => false,
        _ => {
            return Err(syn::Error::new(
                proc_macro2::Span::call_site(),
                "kind must be query or mutation",
            ));
        }
    };
    let description = description.unwrap_or_default();
    let function: ItemFn = syn::parse2(item)?;
    let sig = &function.sig;
    if sig.asyncness.is_some()
        || matches!(sig.safety, syn::Safety::Unsafe(_))
        || sig.abi.is_some()
        || sig.variadic.is_some()
        || !sig.generics.params.is_empty()
    {
        return Err(syn::Error::new_spanned(
            sig,
            "Agentic tools must be synchronous, safe, non-generic Rust functions",
        ));
    }
    let mut fields = Vec::new();
    let mut names = Vec::new();
    for arg in &sig.inputs {
        let FnArg::Typed(arg) = arg else {
            return Err(syn::Error::new_spanned(
                arg,
                "Agentic tools cannot take self",
            ));
        };
        let Pat::Ident(pat) = arg.pat.as_ref() else {
            return Err(syn::Error::new_spanned(
                arg,
                "Tool arguments need simple names",
            ));
        };
        if pat.by_ref.is_some()
            || pat.subpat.is_some()
            || matches!(
                arg.ty.as_ref(),
                Type::Reference(_) | Type::Ptr(_) | Type::ImplTrait(_)
            )
        {
            return Err(syn::Error::new_spanned(
                arg,
                "Tool arguments must be owned JSON values",
            ));
        }
        let ident = &pat.ident;
        let ty = &arg.ty;
        fields.push(quote!(#ident: #ty));
        names.push(ident);
    }
    let unit: Type = syn::parse_quote!(());
    let output = match &sig.output {
        ReturnType::Default => &unit,
        ReturnType::Type(_, ty) => ty,
    };
    let (output, fallible) = result_value(output)?;
    let ident = &sig.ident;
    let call = if fallible {
        quote!(#ident(#(args.#names),*)?)
    } else {
        quote!(#ident(#(args.#names),*))
    };
    let kind = if query {
        quote!(Query)
    } else {
        quote!(Mutation)
    };
    Ok(quote! {
        #function
        const _: () = {
            use ::acacia_editor_rs::agentic as __agentic;
            #[derive(__agentic::serde::Deserialize, __agentic::schemars::JsonSchema)]
            #[serde(crate = "__agentic::serde", deny_unknown_fields)]
            #[schemars(crate = "__agentic::schemars", inline)]
            struct Arguments { #(#fields,)* }
            #[::acacia_script_rs::editor::linkme::distributed_slice(::acacia_script_rs::editor::EDITOR_DECLARATIONS)]
            #[linkme(crate = ::acacia_script_rs::editor::linkme)]
            static DECLARATION: ::acacia_script_rs::editor::EditorDeclaration = ::acacia_script_rs::editor::EditorDeclaration {
                plugin: env!("CARGO_CRATE_NAME"),
                kind: ::acacia_script_rs::editor::EditorDeclarationKind::AgenticTool(::acacia_script_rs::editor::EditorAgenticTool {
                    name: #name, description: #description, query: #query,
                }),
            };
            #[::acacia_script_rs::editor::linkme::distributed_slice(__agentic::TOOLS)]
            #[linkme(crate = ::acacia_script_rs::editor::linkme)]
            static TOOL: __agentic::Registration = __agentic::Registration {
                plugin: env!("CARGO_CRATE_NAME"), name: #name,
                describe: || __agentic::AgenticToolDescriptor {
                    name: #name.into(), description: #description.into(), kind: __agentic::AgenticToolKind::#kind,
                    input_schema: __agentic::schemars::schema_for!(Arguments).to_value(),
                    output_schema: __agentic::schemars::schema_for!(#output).to_value(),
                },
                invoke: |value| {
                    let args: Arguments = __agentic::serde_json::from_value(value).map_err(|error| __agentic::AgenticError::new("invalid_arguments", error.to_string()))?;
                    let value = #call;
                    __agentic::serde_json::to_value(value).map_err(|error| __agentic::AgenticError::new("invalid_result", error.to_string()))
                },
            };
        };
    })
}

fn result_value(ty: &Type) -> syn::Result<(&Type, bool)> {
    if let Type::Path(path) = ty
        && let Some(segment) = path.path.segments.last().filter(|s| s.ident == "Result")
    {
        if let syn::PathArguments::AngleBracketed(args) = &segment.arguments
            && let Some(syn::GenericArgument::Type(value)) = args.args.first()
        {
            return Ok((value, true));
        }
        return Err(syn::Error::new_spanned(ty, "Use Result<T, AgenticError>"));
    }
    Ok((ty, false))
}

pub fn schema(item: TokenStream) -> syn::Result<TokenStream> {
    let mut input: syn::DeriveInput = syn::parse2(item)?;
    if !input.generics.params.is_empty() || matches!(input.data, syn::Data::Union(_)) {
        return Err(syn::Error::new_spanned(
            input,
            "AgenticSchema supports non-generic structs and enums",
        ));
    }
    let name = input.ident.clone();
    input.ident = format_ident!("__AgenticSchema{}", name);
    let mirror = &input.ident;
    input
        .attrs
        .retain(|attr| attr.path().is_ident("serde") || attr.path().is_ident("schemars"));
    let original = name.to_string();
    input.vis = syn::Visibility::Inherited;
    Ok(quote! {
        const _: () = {
            use ::acacia_editor_rs::agentic::schemars as __schemars;
            #[allow(dead_code)]
            #[derive(__schemars::JsonSchema)]
            #[schemars(crate = "__schemars", rename = #original)]
            #input
            impl __schemars::JsonSchema for #name {
                fn schema_name() -> ::std::borrow::Cow<'static, str> { #original.into() }
                fn schema_id() -> ::std::borrow::Cow<'static, str> { concat!(module_path!(), "::", stringify!(#name)).into() }
                fn json_schema(generator: &mut __schemars::SchemaGenerator) -> __schemars::Schema { <#mirror as __schemars::JsonSchema>::json_schema(generator) }
            }
        };
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unsupported_signatures_have_explicit_diagnostics() {
        for source in [
            quote!(
                async fn call() {}
            ),
            quote!(
                unsafe fn call() {}
            ),
            quote!(
                fn call<T>(value: T) {}
            ),
            quote!(
                fn call(value: &str) {}
            ),
            quote!(
                fn call(&self) {}
            ),
        ] {
            assert!(tool(quote!("fixture.call"), source).is_err());
        }
        assert!(tool(
            quote!("fixture.call", kind = "unsafe"),
            quote!(
                fn call() {}
            )
        )
        .is_err());
        assert!(schema(quote!(
            struct Generic<T> {
                value: T,
            }
        ))
        .is_err());
    }
}
