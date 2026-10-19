//! The `#[field(...)]` arguments that say how the inspector shows an authored
//! field: `name`, `order`, `tooltip`, `range(min, max)`, `group`, `end_group`,
//! `hide`, `file_path`, `folder_path` and `bitmask(..)`. Nothing at runtime
//! reads them; the editor lowers each into the field's descriptor attribute,
//! the one the matching C# field attribute (`[InspectorName]`,
//! `[InspectorOrder]`, `[Tooltip]`, `[Range]`, `[Group]`, `[EndGroup]`,
//! `[HideInInspector]`, `[FilePath]`, `[DirPath]`, `[Bitmask]`) gives.

use quote::ToTokens;
use syn::punctuated::Punctuated;
use syn::{Attribute, Expr, Lit, Meta, Path, Token};

use super::int_literal;

const USAGE: &str = "expected `name = \"..\"`, `order = n`, `tooltip = \"..\"`, \
                     `range(min, max)`, `group = \"..\"`, `end_group`, `hide`, `file_path`, \
                     `file_path = \"..\"`, `folder_path` or `bitmask(\"..\", ..)`";

/// One inspector argument of a `#[field]`.
pub enum FieldAttr {
    /// `name = ".."`: the label the inspector shows.
    Name(syn::LitStr),
    /// `order = n`: lower sorts first.
    Order(i32),
    /// `tooltip = ".."`.
    Tooltip(syn::LitStr),
    /// `range(min, max)`: finite slider bounds, `min <= max`.
    Range { min: f32, max: f32 },
    /// `group = ".."`: the field opens a labelled group.
    Group(syn::LitStr),
    /// `end_group`: the open group ends after the field.
    EndGroup,
    /// `hide`: the inspector leaves the field out.
    Hide,
    /// `file_path` or `file_path = ".."`: a file path, picked with the filter.
    FilePath(Option<syn::LitStr>),
    /// `folder_path`: a folder path.
    FolderPath,
    /// `bitmask` or `bitmask(".."..)`: a bitmask with these bit names.
    Bitmask(Vec<syn::LitStr>),
}

impl FieldAttr {
    fn argument(&self) -> &'static str {
        match self {
            Self::Name(_) => "name",
            Self::Order(_) => "order",
            Self::Tooltip(_) => "tooltip",
            Self::Range { .. } => "range",
            Self::Group(_) => "group",
            Self::EndGroup => "end_group",
            Self::Hide => "hide",
            Self::FilePath(_) => "file_path",
            Self::FolderPath => "folder_path",
            Self::Bitmask(_) => "bitmask",
        }
    }
}

/// Add the arguments of one `#[field]` marker to `attributes`, in the order
/// written. A bare `#[field]` adds none; an argument already given, by this
/// marker or an earlier one on the same field, is an error.
pub(super) fn parse_field_args(
    attr: &Attribute,
    attributes: &mut Vec<FieldAttr>,
) -> syn::Result<()> {
    let list = match &attr.meta {
        Meta::Path(_) => return Ok(()),
        Meta::List(list) => list,
        Meta::NameValue(_) => {
            return Err(syn::Error::new_spanned(
                &attr.meta,
                format!(
                "#[field] takes its arguments in a list, e.g. #[field(tooltip = \"..\")]: {USAGE}"
            ),
            ))
        }
    };
    let entries = list.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)?;
    for entry in entries {
        let (path, parsed) = parse_entry(&entry)?;
        if attributes
            .iter()
            .any(|earlier| earlier.argument() == parsed.argument())
        {
            let name = path.to_token_stream().to_string();
            return Err(syn::Error::new_spanned(path, format!("duplicate `{name}`")));
        }
        attributes.push(parsed);
    }
    Ok(())
}

fn parse_entry(entry: &Meta) -> syn::Result<(&Path, FieldAttr)> {
    let path = entry.path();
    let ident = path
        .get_ident()
        .map(ToString::to_string)
        .unwrap_or_default();
    let parsed = match (ident.as_str(), entry) {
        ("name", Meta::NameValue(value)) => FieldAttr::Name(string(value, "name")?),
        ("tooltip", Meta::NameValue(value)) => FieldAttr::Tooltip(string(value, "tooltip")?),
        ("group", Meta::NameValue(value)) => FieldAttr::Group(string(value, "group")?),
        ("file_path", Meta::NameValue(value)) => {
            FieldAttr::FilePath(Some(string(value, "file_path")?))
        }
        ("file_path", Meta::Path(_)) => FieldAttr::FilePath(None),
        ("order", Meta::NameValue(value)) => FieldAttr::Order(int_literal(
            &value.value,
            "`order` takes one integer literal, e.g. `order = 10`",
            "`order`",
        )?),
        ("range", Meta::List(list)) => {
            let usage = "`range` takes two number literals, e.g. `range(0.0, 1.0)`";
            let bounds = list
                .parse_args_with(Punctuated::<Expr, Token![,]>::parse_terminated)
                .map_err(|_| syn::Error::new_spanned(list, usage))?;
            let mut bounds = bounds.iter();
            let (Some(min), Some(max), None) = (bounds.next(), bounds.next(), bounds.next()) else {
                return Err(syn::Error::new_spanned(list, usage));
            };
            let (min, max) = (number(min, usage)?, number(max, usage)?);
            if !min.is_finite() || !max.is_finite() {
                return Err(syn::Error::new_spanned(
                    list,
                    "`range` bounds must be finite 32-bit floats",
                ));
            }
            if min > max {
                return Err(syn::Error::new_spanned(
                    list,
                    "`range` minimum must not exceed its maximum",
                ));
            }
            FieldAttr::Range { min, max }
        }
        ("bitmask", Meta::Path(_)) => FieldAttr::Bitmask(Vec::new()),
        ("bitmask", Meta::List(list)) => {
            let names = list
                .parse_args_with(Punctuated::<syn::LitStr, Token![,]>::parse_terminated)
                .map_err(|_| {
                    syn::Error::new_spanned(
                        list,
                        "`bitmask` takes string literals, e.g. `bitmask(\"Ground\", \"Water\")`",
                    )
                })?;
            FieldAttr::Bitmask(names.into_iter().collect())
        }
        ("end_group", Meta::Path(_)) => FieldAttr::EndGroup,
        ("hide", Meta::Path(_)) => FieldAttr::Hide,
        ("folder_path", Meta::Path(_)) => FieldAttr::FolderPath,
        _ => {
            let name = path.to_token_stream().to_string();
            return Err(syn::Error::new_spanned(
                path,
                format!("unknown `#[field]` argument `{name}`; {USAGE}"),
            ));
        }
    };
    Ok((path, parsed))
}

/// The string `value` assigns to the argument `name`.
fn string(value: &syn::MetaNameValue, name: &str) -> syn::Result<syn::LitStr> {
    match &value.value {
        Expr::Lit(syn::ExprLit {
            lit: Lit::Str(text),
            ..
        }) => Ok(text.clone()),
        _ => Err(syn::Error::new_spanned(
            value,
            format!("`{name}` takes a string, e.g. `{name} = \"..\"`"),
        )),
    }
}

/// An integer or float literal, optionally negated, as the `f32` the C#
/// `[Range]` takes.
fn number(expr: &Expr, usage: &str) -> syn::Result<f32> {
    let (negated, lit) = match expr {
        Expr::Lit(lit) => (false, &lit.lit),
        Expr::Unary(syn::ExprUnary {
            op: syn::UnOp::Neg(_),
            expr: inner,
            ..
        }) => match inner.as_ref() {
            Expr::Lit(lit) => (true, &lit.lit),
            _ => return Err(syn::Error::new_spanned(expr, usage)),
        },
        _ => return Err(syn::Error::new_spanned(expr, usage)),
    };
    let magnitude: f32 = match lit {
        Lit::Float(float) => float.base10_parse()?,
        Lit::Int(int) => int.base10_parse()?,
        _ => return Err(syn::Error::new_spanned(expr, usage)),
    };
    Ok(if negated { -magnitude } else { magnitude })
}
