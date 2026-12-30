use darling::{FromMeta, ast::NestedMeta, util::PreservedStrExpr};
use quote::ToTokens;
use syn::{
    Attribute, Expr, Ident, LitStr, Meta, MetaNameValue, Path, Token,
    parse::{Parse, ParseStream},
    punctuated::Punctuated,
};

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
    #[darling(multiple)]
    pub role: Vec<Bare<Ident>>,
    #[darling(multiple)]
    pub icon: Vec<PreservedStrExpr>,
}

#[derive(FromMeta)]
pub(super) struct FieldOptions {
    #[darling(multiple)]
    pub rename: Vec<LitStr>,
    #[darling(multiple)]
    pub display: Vec<LitStr>,
    #[darling(multiple)]
    pub default: Vec<PreservedStrExpr>,
    #[darling(multiple)]
    pub skip: Vec<Skip>,
    #[darling(multiple)]
    pub attribute: Vec<LitStr>,
    #[darling(multiple)]
    pub tooltip: Vec<LitStr>,
    #[darling(multiple)]
    pub group: Vec<Bare<Path>>,
}

pub(super) struct Bare<T>(pub T);

pub(super) struct Skip;

impl FromMeta for Skip {
    fn from_word() -> darling::Result<Self> {
        Ok(Self)
    }
}

impl<T: Parse> FromMeta for Bare<T> {
    fn from_expr(expr: &Expr) -> darling::Result<Self> {
        syn::parse2(expr.to_token_stream()).map(Self).map_err(Into::into)
    }
}

pub(super) fn parse<T: FromMeta>(attrs: &[Attribute]) -> syn::Result<T> {
    let mut options = Vec::new();
    for attr in super::attributes_named(attrs) {
        let items = attr.parse_args_with(|input: ParseStream| {
            Punctuated::<Meta, Token![,]>::parse_terminated_with(input, parse_option)
        })?;
        options.extend(items.into_iter().map(NestedMeta::Meta));
    }
    T::from_list(&options).map_err(Into::into)
}

fn parse_option(input: ParseStream) -> syn::Result<Meta> {
    let ahead = input.fork();
    let path = ahead.call(Path::parse_mod_style)?;
    if ahead.peek(Token![=]) && (path.is_ident("group") || path.is_ident("category") || path.is_ident("default")) {
        input.call(Path::parse_mod_style)?;
        let eq_token = input.parse()?;
        let value = if path.is_ident("group") {
            // Type paths allow `Keys<A, B>` without an expression's turbofish.
            let value: Path = input.parse()?;
            Expr::Verbatim(value.into_token_stream())
        } else {
            // Meta's parser rejects outer attributes; these options accept the
            // full Expr grammar, including attributes on an overridden value.
            input.parse()?
        };
        return Ok(Meta::NameValue(MetaNameValue { path, eq_token, value }));
    }
    input.parse()
}
