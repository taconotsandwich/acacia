//! The `#[field(...)]` arguments that say how the inspector shows an authored
//! field: `name`, `order`, `tooltip`, `range(min, max)`, `group`, `end_group`,
//! `hide`, `file_path`, `folder_path`, `bitmask(..)` and `inspector = T {..}`,
//! plus `formerly_named(..)`, the keys the field was authored under before.
//! Nothing at runtime reads the inspector ones; the editor lowers each into the field's
//! descriptor attribute, the one the matching C# field attribute
//! (`[InspectorName]`, `[InspectorOrder]`, `[Tooltip]`, `[Range]`, `[Group]`,
//! `[EndGroup]`, `[HideInInspector]`, `[FilePath]`, `[DirPath]`, `[Bitmask]`,
//! or a project's own `InspectorAttribute` subclass) gives.

use quote::ToTokens;
use syn::punctuated::Punctuated;
use syn::{Attribute, Expr, Lit, Member, Meta, Path, Token};

use super::int_literal;

const USAGE: &str = "expected `name = \"..\"`, `order = n`, `tooltip = \"..\"`, \
                     `range(min, max)`, `group = \"..\"`, `end_group`, `hide`, `file_path`, \
                     `file_path = \"..\"`, `folder_path`, `bitmask(\"..\", ..)`, \
                     `formerly_named(\"..\", ..)` or `inspector = Attribute { .. }`";

const FORMERLY_NAMED_USAGE: &str =
    "`formerly_named` takes string literals, e.g. `formerly_named(\"old_name\")`";

const INSPECTOR_USAGE: &str = "`inspector` takes an `#[inspector_attribute]` type as a unit or \
                               struct literal of literal values, e.g. \
                               `inspector = RangeSlider { max: 90.0, label: \"Arc\" }`";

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
    /// `inspector = T { .. }`: an attribute type of the project's own.
    Inspector(Box<InspectorAttr>),
}

/// One `inspector = T { .. }` argument: the type, declared with
/// `#[inspector_attribute]`, and the literal values its fields are given.
pub struct InspectorAttr {
    /// The attribute type, as written.
    pub ty: Path,
    /// The literal as written. The expansion builds it, in code that never
    /// runs, so the compiler checks its fields and their types.
    pub value: Expr,
    /// The fields the literal gives, in the order written.
    pub arguments: Vec<(syn::Ident, InspectorLit)>,
}

/// The literal one argument of an [`InspectorAttr`] is given.
pub enum InspectorLit {
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(syn::LitStr),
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
            Self::Inspector(_) => "inspector",
        }
    }
}

/// Add the arguments of one `#[field]` marker to `attributes`, in the order
/// written, and its `formerly_named` keys to `former_names`. A bare `#[field]`
/// adds none; an argument already given, by this marker or an earlier one on the
/// same field, is an error. `inspector` may be given once per attribute type, as
/// a C# field carries each attribute once.
pub(super) fn parse_field_args(
    attr: &Attribute,
    attributes: &mut Vec<FieldAttr>,
    former_names: &mut Vec<syn::LitStr>,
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
            ));
        }
    };
    let entries = list.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)?;
    for entry in entries {
        if entry.path().is_ident("formerly_named") {
            parse_former_names(&entry, former_names)?;
            continue;
        }
        let (path, parsed) = parse_entry(&entry)?;
        if let FieldAttr::Inspector(inspector) = &parsed {
            let ty = inspector.ty.to_token_stream().to_string();
            if attributes.iter().any(|earlier| {
                matches!(earlier, FieldAttr::Inspector(earlier)
                    if earlier.ty.to_token_stream().to_string() == ty)
            }) {
                return Err(syn::Error::new_spanned(
                    &inspector.ty,
                    format!("`inspector` names `{ty}` twice"),
                ));
            }
        } else if attributes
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

/// `formerly_named("..", ..)`: the names a field or script was authored under
/// before, as C# `[FormerlyNamed]` gives them. Each is non-empty and given once.
pub(crate) fn parse_former_names(
    entry: &Meta,
    former_names: &mut Vec<syn::LitStr>,
) -> syn::Result<()> {
    let Meta::List(list) = entry else {
        return Err(syn::Error::new_spanned(entry, FORMERLY_NAMED_USAGE));
    };
    if !former_names.is_empty() {
        return Err(syn::Error::new_spanned(
            entry.path(),
            "duplicate `formerly_named`",
        ));
    }
    let names = list
        .parse_args_with(Punctuated::<syn::LitStr, Token![,]>::parse_terminated)
        .map_err(|_| syn::Error::new_spanned(list, FORMERLY_NAMED_USAGE))?;
    if names.is_empty() {
        return Err(syn::Error::new_spanned(list, FORMERLY_NAMED_USAGE));
    }
    for name in names {
        if name.value().is_empty() {
            return Err(syn::Error::new_spanned(
                &name,
                "a `formerly_named` name must not be empty",
            ));
        }
        if former_names
            .iter()
            .any(|earlier| earlier.value() == name.value())
        {
            return Err(syn::Error::new_spanned(
                &name,
                format!("`formerly_named` repeats \"{}\"", name.value()),
            ));
        }
        former_names.push(name);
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
        ("inspector", Meta::NameValue(value)) => {
            FieldAttr::Inspector(Box::new(inspector(&value.value)?))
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

/// The attribute an `inspector = ..` argument puts on the field: a unit
/// struct's path or a struct literal whose fields are all literals.
fn inspector(value: &Expr) -> syn::Result<InspectorAttr> {
    let usage = || syn::Error::new_spanned(value, INSPECTOR_USAGE);
    let (ty, fields) = match value {
        Expr::Path(path) if path.qself.is_none() => (&path.path, None),
        Expr::Struct(literal) if literal.qself.is_none() => (&literal.path, Some(&literal.fields)),
        _ => return Err(usage()),
    };
    let mut arguments = Vec::new();
    for field in fields.into_iter().flatten() {
        let Member::Named(name) = &field.member else {
            return Err(usage());
        };
        arguments.push((name.clone(), inspector_literal(&field.expr)?));
    }
    Ok(InspectorAttr {
        ty: ty.clone(),
        value: value.clone(),
        arguments,
    })
}

/// A bool, integer, float or string literal; a number may be negated.
fn inspector_literal(expr: &Expr) -> syn::Result<InspectorLit> {
    let usage = || {
        syn::Error::new_spanned(
            expr,
            "an `inspector` field takes a bool, integer, float or string literal",
        )
    };
    let (negated, lit) = match expr {
        Expr::Lit(lit) => (false, &lit.lit),
        Expr::Unary(syn::ExprUnary {
            op: syn::UnOp::Neg(_),
            expr: inner,
            ..
        }) => match inner.as_ref() {
            Expr::Lit(lit) => (true, &lit.lit),
            _ => return Err(usage()),
        },
        _ => return Err(usage()),
    };
    Ok(match lit {
        Lit::Bool(value) if !negated => InspectorLit::Bool(value.value),
        Lit::Str(text) if !negated => InspectorLit::Str(text.clone()),
        Lit::Int(int) => {
            let magnitude: i64 = int.base10_parse()?;
            InspectorLit::Int(if negated { -magnitude } else { magnitude })
        }
        Lit::Float(float) => {
            let magnitude: f64 = float.base10_parse()?;
            if !magnitude.is_finite() {
                return Err(syn::Error::new_spanned(
                    expr,
                    "an `inspector` float must be finite",
                ));
            }
            InspectorLit::Float(if negated { -magnitude } else { magnitude })
        }
        _ => return Err(usage()),
    })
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
