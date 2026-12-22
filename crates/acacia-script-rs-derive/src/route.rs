//! `#[route(..)]` and the `RouteSchema` derive.

use crate::{
    editor::{Args, named_argument, string_value},
    paths::EDITOR_API,
};
use acacia_scripting_tools::{RouteKind, RouteScope, validate_script_route_name};
use proc_macro2::{Span, TokenStream};
use quote::{format_ident, quote};
use syn::{Expr, ExprLit, FnArg, ItemFn, Lit, Pat, ReturnType, Type, parse::Parser};

/// What `#[route(..)]` declares about the function it is on.
struct Declaration {
    name: String,
    scope: RouteScope,
    kind: RouteKind,
    agent: bool,
    description: String,
}

impl Declaration {
    fn parse(attr: TokenStream) -> syn::Result<Self> {
        let args = Args::parse_terminated.parse2(attr)?;
        let mut args = args.iter();
        let name_arg = args
            .next()
            .ok_or_else(|| syn::Error::new(Span::call_site(), "route requires a name"))?;
        let name = string_value("route name", name_arg)?;
        let (mut scope, mut kind, mut agent, mut description) = (None, None, None, None);
        for arg in args {
            match named_argument(arg) {
                Some((key, value)) if key == "scope" && scope.is_none() => scope = Some(scope_value(value)?),
                Some((key, value)) if key == "kind" && kind.is_none() => kind = Some(kind_value(value)?),
                Some((key, value)) if key == "agent" && agent.is_none() => agent = Some(agent_value(value)?),
                Some((key, value)) if key == "description" && description.is_none() => {
                    description = Some(string_value("description", value)?)
                }
                _ => {
                    return Err(syn::Error::new_spanned(
                        arg,
                        "Expected scope, kind, agent or description, each at most once",
                    ));
                }
            }
        }
        let scope = scope.ok_or_else(|| {
            syn::Error::new_spanned(
                name_arg,
                "route requires `scope = \"launcher\"`, \"project\", \"session\" or \"window\"",
            )
        })?;
        validate_script_route_name(&name, scope).map_err(|error| syn::Error::new_spanned(name_arg, error.message))?;
        Ok(Self {
            name,
            scope,
            kind: kind.unwrap_or_default(),
            agent: agent.unwrap_or(true),
            description: description.unwrap_or_default(),
        })
    }
}

fn scope_value(expr: &Expr) -> syn::Result<RouteScope> {
    let text = string_value("scope", expr)?;
    [
        RouteScope::Launcher,
        RouteScope::Project,
        RouteScope::Session,
        RouteScope::Window,
    ]
    .into_iter()
    .find(|scope| scope.as_str() == text)
    .ok_or_else(|| syn::Error::new_spanned(expr, "scope must be launcher, project, session or window"))
}

fn kind_value(expr: &Expr) -> syn::Result<RouteKind> {
    match string_value("kind", expr)?.as_str() {
        "query" => Ok(RouteKind::Query),
        "mutation" => Ok(RouteKind::Mutation),
        _ => Err(syn::Error::new_spanned(expr, "kind must be query or mutation")),
    }
}

fn agent_value(expr: &Expr) -> syn::Result<bool> {
    match expr {
        Expr::Lit(ExprLit {
            lit: Lit::Bool(agent), ..
        }) => Ok(agent.value),
        _ => Err(syn::Error::new_spanned(expr, "agent must be true or false")),
    }
}

pub fn route(attr: TokenStream, item: TokenStream) -> syn::Result<TokenStream> {
    let Declaration {
        name,
        scope,
        kind,
        agent,
        description,
    } = Declaration::parse(attr)?;
    let function: ItemFn = syn::parse2(item)?;
    let sig = &function.sig;
    if sig.abi.is_some()
        || sig.variadic.is_some()
        || crate::syn_ext::reject_generics(&sig.generics, "").is_err()
        || matches!(sig.safety, syn::Safety::Unsafe(_))
    {
        return Err(syn::Error::new_spanned(
            sig,
            "Routes must be safe, non-generic Rust functions",
        ));
    }
    let mut fields = Vec::new();
    let mut names = Vec::new();
    for arg in &sig.inputs {
        let FnArg::Typed(arg) = arg else {
            return Err(syn::Error::new_spanned(arg, "Routes cannot take self"));
        };
        let Pat::Ident(pat) = arg.pat.as_ref() else {
            return Err(syn::Error::new_spanned(arg, "Route arguments need simple names"));
        };
        if pat.by_ref.is_some()
            || pat.subpat.is_some()
            || matches!(arg.ty.as_ref(), Type::Reference(_) | Type::Ptr(_) | Type::ImplTrait(_))
        {
            return Err(syn::Error::new_spanned(
                arg,
                "Route arguments must be owned JSON values",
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
    let mut call = quote!(#ident(#(args.#names),*));
    if sig.asyncness.is_some() {
        call = quote!(#call.await);
    }
    if fallible {
        call = quote!(#call?);
    }
    let scope_name = scope.as_str();
    let scope = format_ident!("{scope:?}");
    let (kind_name, kind) = match kind {
        RouteKind::Query => ("query", quote!(Query)),
        RouteKind::Mutation => ("mutation", quote!(Mutation)),
    };
    Ok(quote! {
        #function
        const _: () = {
            use #EDITOR_API as __editor;
            #[derive(__editor::serde::Deserialize, __editor::schemars::JsonSchema)]
            #[serde(crate = "__editor::serde", deny_unknown_fields)]
            #[schemars(crate = "__editor::schemars", inline)]
            struct Arguments { #(#fields,)* }
            #[__editor::linkme::distributed_slice(__editor::EDITOR_DECLARATIONS)]
            #[linkme(crate = __editor::linkme)]
            static DECLARATION: __editor::EditorDeclaration = __editor::EditorDeclaration {
                plugin: env!("CARGO_CRATE_NAME"),
                kind: __editor::EditorDeclarationKind::Route(__editor::EditorRoute {
                    name: #name, description: #description, scope: #scope_name, kind: #kind_name, agent: #agent,
                }),
            };
            #[__editor::linkme::distributed_slice(__editor::ROUTES)]
            #[linkme(crate = __editor::linkme)]
            static REGISTRATION: __editor::RouteRegistration = __editor::RouteRegistration {
                plugin: env!("CARGO_CRATE_NAME"), name: #name,
                describe: || __editor::RouteDescriptor {
                    name: #name.into(), description: #description.into(), scope: __editor::RouteScope::#scope,
                    kind: __editor::RouteKind::#kind, agent: #agent,
                    input_schema: __editor::schemars::schema_for!(Arguments).to_value(),
                    output_schema: __editor::schemars::schema_for!(#output).to_value(),
                },
                invoke: |value| ::std::boxed::Box::pin(async move {
                    let args: Arguments = __editor::serde_json::from_value(value)
                        .map_err(|error| __editor::RouteError::new("invalid_arguments", error.to_string()))?;
                    let value = #call;
                    __editor::serde_json::to_value(value)
                        .map_err(|error| __editor::RouteError::new("invalid_result", error.to_string()))
                }),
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
        return Err(syn::Error::new_spanned(ty, "Use Result<T, RouteError>"));
    }
    Ok((ty, false))
}

pub fn schema(item: TokenStream) -> syn::Result<TokenStream> {
    let mut input: syn::DeriveInput = syn::parse2(item)?;
    if !input.generics.params.is_empty() || matches!(input.data, syn::Data::Union(_)) {
        return Err(syn::Error::new_spanned(
            input,
            "RouteSchema supports non-generic structs and enums",
        ));
    }
    let name = input.ident.clone();
    input.ident = format_ident!("__RouteSchema{}", name);
    let mirror = &input.ident;
    input
        .attrs
        .retain(|attr| attr.path().is_ident("serde") || attr.path().is_ident("schemars"));
    let original = name.to_string();
    input.vis = syn::Visibility::Inherited;
    Ok(quote! {
        const _: () = {
            use #EDITOR_API::schemars as __schemars;
            #[allow(dead_code)]
            #[derive(__schemars::JsonSchema)]
            #[schemars(crate = "__schemars", rename = #original)]
            #input
            impl __schemars::JsonSchema for #name {
                fn schema_name() -> ::std::borrow::Cow<'static, str> { #original.into() }
                fn schema_id() -> ::std::borrow::Cow<'static, str> {
                    concat!(module_path!(), "::", stringify!(#name)).into()
                }
                fn json_schema(generator: &mut __schemars::SchemaGenerator) -> __schemars::Schema {
                    <#mirror as __schemars::JsonSchema>::json_schema(generator)
                }
            }
        };
    })
}

#[cfg(test)]
#[path = "tests/route.rs"]
mod tests;
