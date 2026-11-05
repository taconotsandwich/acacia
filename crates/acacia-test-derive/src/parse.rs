use proc_macro2::TokenStream;
use quote::quote;
use syn::{
    Expr, Ident, LitStr, Token,
    parse::{Parse, ParseStream},
    punctuated::Punctuated,
};

pub struct Options(Vec<(Ident, Expr)>);

impl Parse for Options {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let mut options = Vec::new();
        while !input.is_empty() {
            let name: Ident = input.parse()?;
            input.parse::<Token![=]>()?;
            let value: Expr = input.parse()?;
            validate_constant(&value)?;
            if !matches!(
                name.to_string().as_str(),
                "fixture"
                    | "host"
                    | "presentation"
                    | "requires"
                    | "frame_delta_secs"
                    | "fixed_delta_secs"
                    | "max_frames"
                    | "timeout_ms"
                    | "tags"
            ) {
                return Err(syn::Error::new_spanned(name, "unknown Acacia test option"));
            }
            if options.iter().any(|(existing, _)| *existing == name) {
                return Err(syn::Error::new_spanned(
                    name,
                    "duplicate Acacia test option",
                ));
            }
            options.push((name, value));
            if !input.is_empty() {
                input.parse::<Token![,]>()?;
            }
        }
        Ok(Self(options))
    }
}

impl Options {
    pub fn emit(&self) -> TokenStream {
        let updates = self
            .0
            .iter()
            .map(|(name, value)| match name.to_string().as_str() {
                "fixture" => quote! {
                    options.#name = { let value: &str = const { #value }; value.to_owned() };
                },
                "tags" | "requires" => {
                    quote! {
                        options.#name = {
                            let values: &[&str] = const { &#value };
                            values.iter().map(|value| (*value).to_owned()).collect()
                        };
                    }
                }
                _ => quote! { options.#name = const { #value }; },
            });
        quote! { #(#updates)* }
    }
}

pub struct Case {
    pub name: LitStr,
    pub fields: Vec<(Ident, Expr)>,
}

struct Field(Ident, Expr);

impl Parse for Field {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let ident = input.parse()?;
        input.parse::<Token![=]>()?;
        let value = input.parse()?;
        validate_constant(&value)?;
        Ok(Self(ident, value))
    }
}

fn validate_constant(value: &Expr) -> syn::Result<()> {
    match value {
        Expr::Lit(_) | Expr::Path(_) => Ok(()),
        Expr::Paren(value) => validate_constant(&value.expr),
        Expr::Unary(value) if matches!(value.op, syn::UnOp::Neg(_)) => {
            validate_constant(&value.expr)
        }
        Expr::Array(value) => value.elems.iter().try_for_each(validate_constant),
        Expr::Reference(value) if value.mutability.is_none() => validate_constant(&value.expr),
        Expr::Call(call)
            if call.args.len() == 1
                && matches!(call.func.as_ref(),
            Expr::Path(path) if path.path.is_ident("Some")) =>
        {
            validate_constant(&call.args[0])
        }
        _ => Err(syn::Error::new_spanned(
            value,
            "test metadata requires a literal, named constant, array, or Option; authored expressions cannot run during discovery",
        )),
    }
}

impl Parse for Case {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let name: LitStr = input.parse()?;
        if name.value().is_empty() {
            return Err(syn::Error::new_spanned(name, "case name cannot be empty"));
        }
        let mut fields = Vec::new();
        if !input.is_empty() {
            input.parse::<Token![,]>()?;
            for Field(name, value) in Punctuated::<Field, Token![,]>::parse_terminated(input)? {
                if fields.iter().any(|(existing, _)| *existing == name) {
                    return Err(syn::Error::new_spanned(name, "duplicate case parameter"));
                }
                fields.push((name, value));
            }
        }
        Ok(Self { name, fields })
    }
}
