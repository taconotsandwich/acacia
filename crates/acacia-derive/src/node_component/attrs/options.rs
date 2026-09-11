use darling::{ast::NestedMeta, util::PreservedStrExpr, FromMeta};
use quote::ToTokens;
use syn::{parse::Parse, punctuated::Punctuated, Attribute, Expr, Ident, LitStr, Meta, Token};

#[derive(FromMeta)]
pub(super) struct ContainerOptions {
    #[darling(multiple)]
    pub key: Vec<LitStr>,
    #[darling(multiple)]
    pub name: Vec<LitStr>,
    #[darling(multiple)]
    pub display: Vec<LitStr>,
    #[darling(multiple)]
    pub category: Vec<PreservedStrExpr>,
    #[darling(multiple)]
    pub classification: Vec<Bare<Ident>>,
    #[darling(multiple)]
    pub dimension: Vec<Bare<Ident>>,
}

pub(super) struct Bare<T>(pub T);

impl<T: Parse> FromMeta for Bare<T> {
    fn from_expr(expr: &Expr) -> darling::Result<Self> {
        syn::parse2(expr.to_token_stream())
            .map(Self)
            .map_err(Into::into)
    }
}

pub(super) fn parse<T: FromMeta>(attrs: &[Attribute]) -> syn::Result<T> {
    let mut options = Vec::new();
    for attr in super::attributes_named(attrs) {
        let items = attr.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)?;
        options.extend(items.into_iter().map(NestedMeta::Meta));
    }
    T::from_list(&options).map_err(Into::into)
}
