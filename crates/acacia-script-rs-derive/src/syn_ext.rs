//! Shared `syn` parsing and error-reporting helpers for attribute macros.

use proc_macro2::TokenStream;
use quote::quote;
use syn::{Expr, ExprLit, ItemImpl, Lit, LitStr, Type};

/// Expand `build` and emit a compile error beside the original `item` on failure.
pub(crate) fn expand_keeping_item(item: &TokenStream, build: impl FnOnce() -> syn::Result<TokenStream>) -> TokenStream {
    build().unwrap_or_else(|error| {
        let error = error.to_compile_error();
        quote!(#error #item)
    })
}

/// Reject any generic parameters or where clauses with `message`.
pub(crate) fn reject_generics(generics: &syn::Generics, message: impl std::fmt::Display) -> syn::Result<()> {
    if !generics.params.is_empty() || generics.where_clause.is_some() {
        return Err(syn::Error::new_spanned(generics, message));
    }
    Ok(())
}

/// Parse an `impl <expected_trait> for Type` without generic parameters or where clauses.
pub(crate) fn parse_concrete_impl(item: &TokenStream, expected_trait: &str, err_msg: &str) -> syn::Result<ItemImpl> {
    let input: ItemImpl = syn::parse2(item.clone())?;
    let has_trait = input
        .trait_
        .as_ref()
        .is_some_and(|(path, _)| path.segments.last().is_some_and(|part| part.ident == expected_trait));
    if !has_trait || !input.generics.params.is_empty() || input.generics.where_clause.is_some() {
        return Err(syn::Error::new_spanned(&input, err_msg));
    }
    Ok(input)
}

/// Extract the trailing identifier from a concrete `Type::Path`.
pub(crate) fn concrete_type_ident<'a>(ty: &'a Type, err_msg: &str) -> syn::Result<&'a syn::Ident> {
    match ty {
        Type::Path(path) => path
            .path
            .segments
            .last()
            .map(|seg| &seg.ident)
            .ok_or_else(|| syn::Error::new_spanned(ty, err_msg)),
        _ => Err(syn::Error::new_spanned(ty, err_msg)),
    }
}

/// Unwrap an optionally negated literal expression.
pub(crate) fn strip_negated_lit(expr: &Expr) -> Option<(bool, &Lit)> {
    match expr {
        Expr::Lit(lit) => Some((false, &lit.lit)),
        Expr::Unary(syn::ExprUnary {
            op: syn::UnOp::Neg(_),
            expr: inner,
            ..
        }) => match inner.as_ref() {
            Expr::Lit(lit) => Some((true, &lit.lit)),
            _ => None,
        },
        _ => None,
    }
}

/// Parse a possibly-negated integer literal that fits an `i32`.
pub(crate) fn i32_literal(expr: &Expr, usage: &str, name: &str) -> syn::Result<i32> {
    let Some((negated, Lit::Int(int))) = strip_negated_lit(expr) else {
        return Err(syn::Error::new_spanned(expr, usage));
    };
    let magnitude: i64 = int.base10_parse()?;
    let value = if negated { -magnitude } else { magnitude };
    i32::try_from(value)
        .map_err(|_| syn::Error::new_spanned(int, format!("{name} must fit in a 32-bit signed integer")))
}

/// Parse an `order = <integer>` expression.
pub(crate) fn order_value(expr: &Expr) -> syn::Result<i32> {
    i32_literal(expr, "`order` takes an integer literal", "`order`")
}

/// Parse an integer or float literal, optionally negated, as `f32`.
pub(crate) fn f32_literal(expr: &Expr, usage: &str) -> syn::Result<f32> {
    let Some((negated, lit)) = strip_negated_lit(expr) else {
        return Err(syn::Error::new_spanned(expr, usage));
    };
    let magnitude: f32 = match lit {
        Lit::Float(float) => float.base10_parse()?,
        Lit::Int(int) => int.base10_parse()?,
        _ => return Err(syn::Error::new_spanned(expr, usage)),
    };
    Ok(if negated { -magnitude } else { magnitude })
}

/// Extract a non-empty string literal without surrounding whitespace.
pub(crate) fn non_empty_trimmed_str_lit(expr: &Expr) -> Option<LitStr> {
    match expr {
        Expr::Lit(ExprLit {
            lit: Lit::Str(text), ..
        }) if !text.value().trim().is_empty() && text.value().trim() == text.value() => Some(text.clone()),
        _ => None,
    }
}

/// Name and literal value of a `name = <literal>` expression.
pub(crate) fn named_lit_argument(arg: &Expr) -> Option<(String, &Lit)> {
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
