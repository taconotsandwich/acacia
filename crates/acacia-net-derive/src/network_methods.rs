use crate::paths::NET;
use crate::paths::SCRIPT_API;
use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::{FnArg, ImplItem, ItemImpl, LitStr, Pat, ReturnType, Type, spanned::Spanned};

/// The item an RPC attribute was put on, with the error that says where the attribute belongs.
///
/// [`expand`] removes the attributes it reads, so one that expands by itself is on something else.
/// The item stays, so that its uses do not add errors of their own.
pub fn misplaced(attribute: &str, item: TokenStream) -> TokenStream {
    let error = syn::Error::new(
        proc_macro2::Span::call_site(),
        format!("write #[{attribute}] on a method in an impl that has #[network_methods]"),
    )
    .to_compile_error();
    quote!(#item #error)
}

pub fn expand(mut item: ItemImpl) -> syn::Result<TokenStream> {
    if item.trait_.is_some() || !item.generics.params.is_empty() || item.generics.where_clause.is_some() {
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
    if path.qself.is_some() || path.path.segments.iter().any(|part| !part.arguments.is_empty()) {
        return Err(syn::Error::new_spanned(path, "expected a concrete script type"));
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
            return Err(syn::Error::new_spanned(method, "an RPC has exactly one direction"));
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
            return Err(syn::Error::new_spanned(attribute, "predicted inputs require ownership"));
        }
        let sig = &method.sig;
        let unit = matches!(&sig.output, ReturnType::Default)
            || matches!(&sig.output, ReturnType::Type(_, ty) if matches!(&**ty, Type::Tuple(tuple) if tuple.elems.is_empty()));
        if !unit
            || sig.asyncness.is_some()
            || sig.constness.is_some()
            || matches!(sig.safety, syn::Safety::Unsafe(_))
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
            if matches!(receiver.kind, syn::ReceiverKind::Reference(_, _, Some(_))))
        {
            return Err(syn::Error::new_spanned(sig, "RPC handlers start with &mut self"));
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
        let mut shapes = Vec::new();
        for (index, input) in inputs.enumerate() {
            let FnArg::Typed(argument) = input else {
                unreachable!();
            };
            if index == 0 && is_type(&argument.ty, "RpcContext") {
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
            let ty = &argument.ty;
            if let Type::Reference(_) = &**ty {
                return Err(syn::Error::new_spanned(
                    ty,
                    "RPC arguments must be owned network values",
                ));
            }
            // The argument's own NetWire impl names it, whatever it is called.
            shapes.push(quote!(<#ty as #NET::RpcWire>::shape()));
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
        let direction = if server { quote!(Server) } else { quote!(Client) };
        let method_id = quote!({
            const LENGTH: usize =
                <#script_type as #SCRIPT_API::ScriptNetworkContract>::NETWORK_CONTRACT.len()
                + 2 + #wire_name.len();
            const PATH: [u8; LENGTH] = #NET::contract_path(
                <#script_type as #SCRIPT_API::ScriptNetworkContract>::NETWORK_CONTRACT,
                #wire_name,
            );
            #NET::method_id_bytes(&PATH)
        });
        metadata.push(quote! {
            #SCRIPT_API::ScriptRpcMethod {
                id: #method_id,
                script_type: #NET::script_type_id(
                    concat!(env!("CARGO_CRATE_NAME"), "::", #script_name)),
                signature: #NET::rpc_signature_id(&[#(#shapes),*]),
                direction: #SCRIPT_API::ScriptRpcDirection::#direction,
                require_owner: #require_owner,
                predict: #predict,
            }
        });
        let locals: Vec<_> = (0..types.len())
            .map(|index| format_ident!("__argument_{index}"))
            .collect();
        let context = if has_context {
            quote! {
                let __context = *ctx.resource::<#NET::RpcContext>()
                    .ok_or(#SCRIPT_API::ScriptRpcInvocationError::InvalidArguments)?;
            }
        } else {
            quote!()
        };
        let mut calls = vec![quote!(ctx)];
        if has_context {
            calls.push(quote!(__context));
        }
        calls.extend(locals.iter().map(|name| quote!(#name)));
        let net = NET;
        dispatch.push(quote! {
            id if id == #method_id => {
                let (#(#locals,)*): (#(#types,)*) =
                    #net::decode_arguments(ctx, arguments, |__r| {
                        Ok((#(<#types as #net::NetWire>::decode(__r)?,)*))
                    })?;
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
                "single" => (quote!(Single(__recipient)), quote!(__recipient: #NET::ConnectionId,)),
                _ => {
                    return Err(syn::Error::new_spanned(
                        attribute,
                        "target must be all, owner, others, observers, or single",
                    ));
                }
            };
            (quote!(Some(#NET::RpcTarget::#target)), recipient)
        };
        senders.push(quote! {
            pub fn #send_name(
                __ctx: &#SCRIPT_API::ScriptCtx<'_>,
                #(#args: #types,)*
                #recipient
            ) -> Result<(), #net::NetError> {
                let mut __payload = ::std::vec::Vec::new();
                #net::encode_arguments(__ctx, &mut __payload, |__w| {
                    #( #net::NetWire::encode(&#args, __w)?;)*
                    Ok(())
                })?;
                #net::send_script_rpc::<Self>(__ctx, #method_id, #target, &__payload)
            }
        });
        method
            .attrs
            .retain(|attr| !attr.path().is_ident("server_rpc") && !attr.path().is_ident("client_rpc"));
    }
    if metadata.is_empty() {
        return Err(syn::Error::new(
            item.span(),
            "network_methods requires at least one RPC handler",
        ));
    }
    let count = metadata.len();
    Ok(quote! {
        #item
        impl #SCRIPT_API::ScriptRpcMethods for #script_type {
            fn rpc_methods() -> &'static [#SCRIPT_API::ScriptRpcMethod] {
                // Each signature id is built from the argument shapes once.
                static METHODS: ::std::sync::LazyLock<[#SCRIPT_API::ScriptRpcMethod; #count]> =
                    ::std::sync::LazyLock::new(|| [#(#metadata),*]);
                &*METHODS
            }
            fn invoke_rpc(
                &mut self, ctx: &mut #SCRIPT_API::ScriptCtx<'_>, method: u64, arguments: &[u8],
            ) -> Result<(), #SCRIPT_API::ScriptRpcInvocationError> {
                match method {
                    #(#dispatch,)*
                    _ => Err(#SCRIPT_API::ScriptRpcInvocationError::UnknownMethod),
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

#[cfg(test)]
#[path = "tests/network_methods/mod.rs"]
mod tests;
