use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::{spanned::Spanned, FnArg, ImplItem, ItemImpl, LitStr, Pat, ReturnType, Type};

pub fn expand(mut item: ItemImpl) -> syn::Result<TokenStream> {
    if item.trait_.is_some()
        || !item.generics.params.is_empty()
        || item.generics.where_clause.is_some()
    {
        return Err(syn::Error::new_spanned(
            item,
            "network_methods requires a nongeneric inherent impl",
        ));
    }
    let Type::Path(path) = &*item.self_ty else {
        return Err(syn::Error::new_spanned(
            &item.self_ty,
            "expected a concrete script type",
        ));
    };
    if path.qself.is_some()
        || path
            .path
            .segments
            .iter()
            .any(|part| !part.arguments.is_empty())
    {
        return Err(syn::Error::new_spanned(
            path,
            "expected a concrete script type",
        ));
    }
    let script_name = path.path.segments.last().unwrap().ident.to_string();
    let script_type = item.self_ty.clone();
    let mut metadata = Vec::new();
    let mut dispatch = Vec::new();
    let mut senders = Vec::new();
    let mut wire_names = std::collections::BTreeSet::new();
    let existing_names: std::collections::BTreeSet<_> = item
        .items
        .iter()
        .filter_map(|member| {
            if let ImplItem::Fn(method) = member {
                Some(method.sig.ident.to_string())
            } else {
                None
            }
        })
        .collect();
    for member in &mut item.items {
        let ImplItem::Fn(method) = member else {
            continue;
        };
        let attributes: Vec<_> = method
            .attrs
            .iter()
            .filter(|attr| attr.path().is_ident("server_rpc") || attr.path().is_ident("client_rpc"))
            .cloned()
            .collect();
        if attributes.is_empty() {
            continue;
        }
        if attributes.len() != 1 {
            return Err(syn::Error::new_spanned(
                method,
                "an RPC has exactly one direction",
            ));
        }
        let attribute = &attributes[0];
        let server = attribute.path().is_ident("server_rpc");
        let mut wire_name = method.sig.ident.to_string();
        let mut require_owner = server;
        let mut predict = false;
        let mut target = "all".to_owned();
        if let syn::Meta::List(_) = &attribute.meta {
            attribute.parse_nested_meta(|meta| {
                if meta.path.is_ident("name") {
                    wire_name = meta.value()?.parse::<LitStr>()?.value();
                } else if meta.path.is_ident("require_owner") && server {
                    require_owner = meta.value()?.parse::<syn::LitBool>()?.value;
                } else if meta.path.is_ident("predict") && server {
                    predict = if meta.input.peek(syn::Token![=]) {
                        meta.value()?.parse::<syn::LitBool>()?.value
                    } else {
                        true
                    };
                } else if meta.path.is_ident("target") && !server {
                    target = meta.value()?.parse::<LitStr>()?.value();
                } else {
                    return Err(meta.error("unsupported RPC attribute"));
                }
                Ok(())
            })?;
        } else if !matches!(attribute.meta, syn::Meta::Path(_)) {
            return Err(syn::Error::new_spanned(attribute, "invalid RPC attribute"));
        }
        if wire_name.trim().is_empty() || !wire_names.insert(wire_name.clone()) {
            return Err(syn::Error::new_spanned(
                attribute,
                "RPC wire names must be nonempty and unique",
            ));
        }
        if predict && !require_owner {
            return Err(syn::Error::new_spanned(
                attribute,
                "predicted inputs require ownership",
            ));
        }
        let sig = &method.sig;
        let unit = matches!(&sig.output, ReturnType::Default)
            || matches!(&sig.output, ReturnType::Type(_, ty) if matches!(&**ty, Type::Tuple(tuple) if tuple.elems.is_empty()));
        if !unit
            || sig.asyncness.is_some()
            || sig.constness.is_some()
            || sig.unsafety.is_some()
            || sig.abi.is_some()
            || sig.variadic.is_some()
            || !sig.generics.params.is_empty()
            || sig.generics.where_clause.is_some()
        {
            return Err(syn::Error::new_spanned(
                sig,
                "RPC handlers must be synchronous nongeneric safe methods returning ()",
            ));
        }
        let mut inputs = sig.inputs.iter();
        if !matches!(inputs.next(), Some(FnArg::Receiver(receiver))
            if receiver.reference.is_some() && receiver.mutability.is_some() && receiver.colon_token.is_none())
        {
            return Err(syn::Error::new_spanned(
                sig,
                "RPC handlers start with &mut self",
            ));
        }
        let Some(FnArg::Typed(ctx)) = inputs.next() else {
            return Err(syn::Error::new_spanned(
                sig,
                "RPC handlers require &mut ScriptCtx after self",
            ));
        };
        if !matches!(&*ctx.ty, Type::Reference(reference)
            if reference.mutability.is_some() && is_type(&reference.elem, "ScriptCtx"))
        {
            return Err(syn::Error::new_spanned(
                ctx,
                "RPC handlers require &mut ScriptCtx after self",
            ));
        }
        let mut has_context = false;
        let mut args = Vec::new();
        let mut types = Vec::new();
        let mut wire_types = Vec::new();
        for (index, input) in inputs.enumerate() {
            let FnArg::Typed(argument) = input else {
                unreachable!();
            };
            if index == 0 && is_type(&argument.ty, "ScriptRpcContext") {
                has_context = true;
                continue;
            }
            let Pat::Ident(pattern) = &*argument.pat else {
                return Err(syn::Error::new_spanned(
                    argument,
                    "RPC arguments use plain named parameters",
                ));
            };
            if pattern.by_ref.is_some() || pattern.subpat.is_some() {
                return Err(syn::Error::new_spanned(
                    pattern,
                    "RPC arguments use plain named parameters",
                ));
            }
            if pattern.ident.to_string().starts_with("__") {
                return Err(syn::Error::new_spanned(
                    pattern,
                    "RPC argument names cannot start with __",
                ));
            }
            wire_types.push(wire_type(&argument.ty)?);
            args.push(pattern.ident.clone());
            types.push(argument.ty.clone());
        }
        let method_name = &sig.ident;
        let send_name = format_ident!("send_{}", method_name);
        if existing_names.contains(&send_name.to_string()) {
            return Err(syn::Error::new_spanned(
                sig,
                "generated RPC sender conflicts with an existing method",
            ));
        }
        let signature = format!("acacia.rpc:{}", wire_types.join(","));
        let direction = if server {
            quote!(Server)
        } else {
            quote!(Client)
        };
        let method_id = quote!({
            const LENGTH: usize =
                <#script_type as ::acacia_script_rs::rpc::ScriptNetworkContract>::NETWORK_CONTRACT.len()
                + 2 + #wire_name.len();
            const PATH: [u8; LENGTH] = ::acacia_net::rpc::generated::contract_path(
                <#script_type as ::acacia_script_rs::rpc::ScriptNetworkContract>::NETWORK_CONTRACT,
                #wire_name,
            );
            ::acacia_net::rpc::generated::method_id_bytes(&PATH)
        });
        metadata.push(quote! {
            ::acacia_script_rs::rpc::ScriptRpcMethod {
                id: #method_id,
                script_type: ::acacia_net::rpc::generated::script_type_id(
                    concat!(env!("CARGO_CRATE_NAME"), "::", #script_name)),
                signature: ::acacia_net::rpc::generated::method_id(#signature),
                direction: ::acacia_script_rs::rpc::ScriptRpcDirection::#direction,
                require_owner: #require_owner,
                predict: #predict,
            }
        });
        let locals: Vec<_> = (0..types.len())
            .map(|index| format_ident!("__argument_{index}"))
            .collect();
        let context = if has_context {
            quote! {
                let __context = *ctx.resource::<::acacia_net::rpc::ScriptRpcContext>()
                    .ok_or(::acacia_script_rs::rpc::ScriptRpcInvocationError::InvalidArguments)?;
            }
        } else {
            quote!()
        };
        let mut calls = vec![quote!(ctx)];
        if has_context {
            calls.push(quote!(__context));
        }
        calls.extend(locals.iter().map(|name| quote!(#name)));
        dispatch.push(quote! {
            id if id == #method_id => {
                let mut __cursor = arguments;
                #(
                    let #locals: #types = ::acacia_net::core::codec::take_bounded_str(&mut __cursor)
                        .map_err(|_| ::acacia_script_rs::rpc::ScriptRpcInvocationError::InvalidArguments)?;
                )*
                if !__cursor.is_empty() {
                    return Err(::acacia_script_rs::rpc::ScriptRpcInvocationError::InvalidArguments);
                }
                #context
                self.#method_name(#(#calls),*);
                Ok(())
            }
        });
        let (target, recipient) = if server {
            (quote!(None), quote!())
        } else {
            let (target, recipient) = match target.as_str() {
                "all" => (quote!(All), quote!()),
                "owner" => (quote!(Owner), quote!()),
                "others" => (quote!(Others), quote!()),
                "observers" => (quote!(Observers), quote!()),
                "single" => (
                    quote!(Single(__recipient)),
                    quote!(__recipient: ::acacia_net::core::net::ConnectionId,),
                ),
                _ => {
                    return Err(syn::Error::new_spanned(
                        attribute,
                        "target must be all, owner, others, observers, or single",
                    ))
                }
            };
            (
                quote!(Some(::acacia_net::rpc::RpcTarget::#target)),
                recipient,
            )
        };
        senders.push(quote! {
            pub fn #send_name(
                __ctx: &::acacia_script_rs::ScriptCtx<'_>,
                #(#args: #types,)*
                #recipient
                __input_tick: u32,
            ) -> Result<(), ::acacia_net::rpc::ScriptRpcError> {
                let mut __payload = ::std::vec::Vec::new();
                ::acacia_net::core::codec::encode_bounded_into_str(&(#(#args,)*), &mut __payload)
                    .map_err(|_| ::acacia_net::rpc::ScriptRpcError::Capacity)?;
                ::acacia_net::rpc::generated::send::<Self>(__ctx, #method_id, __input_tick, #target, &__payload)
            }
        });
        method.attrs.retain(|attr| {
            !attr.path().is_ident("server_rpc") && !attr.path().is_ident("client_rpc")
        });
    }
    if metadata.is_empty() {
        return Err(syn::Error::new(
            item.span(),
            "network_methods requires at least one RPC handler",
        ));
    }
    Ok(quote! {
        #item
        impl ::acacia_script_rs::rpc::ScriptRpcMethods for #script_type {
            const RPC_METHODS: &'static [::acacia_script_rs::rpc::ScriptRpcMethod] = &[#(#metadata),*];
            fn invoke_rpc(
                &mut self, ctx: &mut ::acacia_script_rs::ScriptCtx<'_>, method: u64, arguments: &[u8],
            ) -> Result<(), ::acacia_script_rs::rpc::ScriptRpcInvocationError> {
                match method {
                    #(#dispatch,)*
                    _ => Err(::acacia_script_rs::rpc::ScriptRpcInvocationError::UnknownMethod),
                }
            }
        }
        impl #script_type { #(#senders)* }
    })
}

fn is_type(ty: &Type, name: &str) -> bool {
    matches!(ty, Type::Path(path) if path.qself.is_none() &&
        path.path.segments.last().is_some_and(|segment| segment.ident == name))
}

fn wire_type(ty: &Type) -> syn::Result<String> {
    let Type::Path(path) = ty else {
        return Err(syn::Error::new_spanned(
            ty,
            "RPC arguments must be owned postcard values",
        ));
    };
    let last = path.path.segments.last().unwrap();
    let name = last.ident.to_string();
    match name.as_str() {
        "u8" | "i8" | "u16" | "i16" | "u32" | "i32" | "u64" | "i64" | "f32" | "f64" | "bool" => {
            Ok(name)
        }
        "String" => Ok("string".into()),
        "Vec2" => Ok("vector2".into()),
        "Vec3" => Ok("vector3".into()),
        "Vec4" => Ok("vector4".into()),
        "Quat" => Ok("quaternion".into()),
        "Vec" | "Option" => {
            let syn::PathArguments::AngleBracketed(arguments) = &last.arguments else {
                return Err(syn::Error::new_spanned(ty, "expected one RPC element type"));
            };
            if arguments.args.len() != 1 {
                return Err(syn::Error::new_spanned(ty, "expected one RPC element type"));
            }
            let Some(syn::GenericArgument::Type(element)) = arguments.args.first() else {
                return Err(syn::Error::new_spanned(ty, "expected one RPC element type"));
            };
            let element = wire_type(element)?;
            if element.contains('<') || element.starts_with("vector") || element == "quaternion" {
                return Err(syn::Error::new_spanned(
                    ty,
                    "RPC collections contain primitive scalar or string values",
                ));
            }
            let kind = if name == "Vec" { "seq" } else { "option" };
            Ok(format!("{kind}<{element}>"))
        }
        _ => Err(syn::Error::new_spanned(ty, "unsupported RPC wire type")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsupported_rpc_handlers_fail_during_generation() {
        for method in [
            "async fn call(&mut self, ctx: &mut ScriptCtx) {}",
            "fn call(ctx: &mut ScriptCtx) {}",
            "fn call(&self, ctx: &mut ScriptCtx) {}",
            "fn call(&mut self, ctx: &ScriptCtx) {}",
            "fn call(&mut self, ctx: &mut ScriptCtx) -> u64 { 1 }",
            "fn call<T>(&mut self, ctx: &mut ScriptCtx, value: T) {}",
            "fn call(&mut self, ctx: &mut ScriptCtx, value: &str) {}",
            "fn call(&mut self, ctx: &mut ScriptCtx, value: Vec<Vec<u32>>) {}",
        ] {
            let source = format!("impl Actor {{ #[server_rpc] {method} }}");
            let parsed = syn::parse_str::<ItemImpl>(&source).unwrap();
            let error = expand(parsed).err();
            assert!(error.is_some(), "accepted unsupported RPC: {source}");
        }
    }

    #[test]
    fn invalid_routing_policy_is_rejected_at_the_handler() {
        let input = syn::parse_quote! {
            impl Actor {
                #[client_rpc(target = "unknown")]
                fn call(&mut self, ctx: &mut ScriptCtx) {}
            }
        };
        let error = expand(input).unwrap_err();
        assert!(error.to_string().contains("target must be"));
    }
}
