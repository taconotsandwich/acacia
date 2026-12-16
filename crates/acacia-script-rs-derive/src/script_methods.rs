//! `#[script_methods]`: list a script's inherent methods for timeline
//! method-call clips and generate their name dispatch.

use proc_macro2::TokenStream;
use quote::quote;
use syn::ext::IdentExt;
use syn::{FnArg, ImplItem, ImplItemFn, ItemImpl, ReturnType, Type};

const SHAPE: &str = "script methods take `&mut self` or `&self`, optionally one `&mut ScriptCtx`, \
                     and return nothing; they must be synchronous, safe and not generic";

struct Method {
    name: String,
    ident: syn::Ident,
    takes_ctx: bool,
}

pub(crate) fn expand(attr: TokenStream, item: TokenStream) -> TokenStream {
    expand_impl(attr, item).unwrap_or_else(syn::Error::into_compile_error)
}

fn expand_impl(attr: TokenStream, item: TokenStream) -> syn::Result<TokenStream> {
    if !attr.is_empty() {
        return Err(syn::Error::new_spanned(attr, "#[script_methods] takes no arguments"));
    }
    let block: ItemImpl = syn::parse2(item)?;
    if let Some((path, _)) = &block.trait_ {
        return Err(syn::Error::new_spanned(
            path,
            "#[script_methods] goes on an inherent impl, not a trait impl",
        ));
    }
    if !block.generics.params.is_empty() || block.generics.where_clause.is_some() {
        return Err(syn::Error::new_spanned(
            &block.generics,
            "#[script_methods] goes on the impl of a non-generic script type",
        ));
    }
    let mut methods = block
        .items
        .iter()
        .filter_map(|item| match item {
            ImplItem::Fn(function) => Some(method(function)),
            _ => None,
        })
        .collect::<syn::Result<Vec<_>>>()?;
    if methods.is_empty() {
        return Err(syn::Error::new_spanned(
            &block.self_ty,
            "#[script_methods] found no methods in this impl",
        ));
    }
    // Ordinal order, the order the managed generator lists C# methods in.
    methods.sort_by(|left, right| left.name.cmp(&right.name));

    let ty = &block.self_ty;
    let names = methods.iter().map(|method| &method.name);
    let arms = methods.iter().map(|method| {
        let (name, ident) = (&method.name, &method.ident);
        if method.takes_ctx {
            quote!(#name => self.#ident(ctx),)
        } else {
            quote!(#name => self.#ident(),)
        }
    });
    Ok(quote! {
        #block

        impl ::acacia_script_rs::__private::ScriptMethods for #ty {
            const METHODS: &'static [&'static str] = &[#(#names),*];

            #[allow(unused_variables)]
            fn invoke_method(
                &mut self,
                ctx: &mut ::acacia_script_rs::__private::ScriptCtx<'_>,
                method: &str,
            ) -> bool {
                match method {
                    #(#arms)*
                    _ => return false,
                }
                true
            }
        }
    })
}

fn method(function: &ImplItemFn) -> syn::Result<Method> {
    let sig = &function.sig;
    let unit = match &sig.output {
        ReturnType::Default => true,
        ReturnType::Type(_, ty) => matches!(&**ty, Type::Tuple(tuple) if tuple.elems.is_empty()),
    };
    let mut inputs = sig.inputs.iter();
    let receiver = matches!(inputs.next(), Some(FnArg::Receiver(receiver))
        if matches!(receiver.kind, syn::ReceiverKind::Reference(..)));
    let ctx = inputs.next();
    let ctx_ok = match ctx {
        None => true,
        Some(FnArg::Typed(ctx)) => matches!(&*ctx.ty, Type::Reference(reference)
            if reference.mutability.is_some() && is_script_ctx(&reference.elem)),
        Some(FnArg::Receiver(_)) => false,
    };
    if !unit
        || !receiver
        || !ctx_ok
        || inputs.next().is_some()
        || sig.asyncness.is_some()
        || matches!(sig.safety, syn::Safety::Unsafe(_))
        || sig.abi.is_some()
        || sig.variadic.is_some()
        || !sig.generics.params.is_empty()
        || sig.generics.where_clause.is_some()
    {
        return Err(syn::Error::new_spanned(
            sig,
            format!("script method `{}`: {SHAPE}", sig.ident),
        ));
    }
    let name = sig.ident.unraw().to_string();
    if !name.is_ascii() {
        return Err(syn::Error::new_spanned(
            &sig.ident,
            format!("script method `{name}` must have an ASCII name"),
        ));
    }
    Ok(Method {
        name,
        ident: sig.ident.clone(),
        takes_ctx: ctx.is_some(),
    })
}

fn is_script_ctx(ty: &Type) -> bool {
    matches!(ty, Type::Path(path)
        if path.qself.is_none()
            && path.path.segments.last().is_some_and(|segment| segment.ident == "ScriptCtx"))
}

#[cfg(test)]
#[path = "tests/script_methods.rs"]
mod tests;
