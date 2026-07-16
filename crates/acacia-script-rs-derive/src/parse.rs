//! Parsing and validation for `#[script]`: the `#[script(...)]` argument grammar
//! (`rename`, `access(...)`), the struct itself, and its `#[field]` markers.

use proc_macro2::TokenStream;
use quote::ToTokens;
use syn::parse::Parser;
use syn::punctuated::Punctuated;
use syn::spanned::Spanned;
use syn::{Data, DeriveInput, Expr, ExprLit, Field, Lit, LitStr, Member, Meta, Path, Token};

/// The four declared-access axes, parsed from
/// `access(read(..), write(..), resource_read(..), resource_write(..))`. Names
/// are recorded verbatim as they were written (resolution is host-side).
#[derive(Default)]
pub struct AccessLists {
    pub component_reads: Vec<String>,
    pub component_writes: Vec<String>,
    pub resource_reads: Vec<String>,
    pub resource_writes: Vec<String>,
}

/// A fully parsed, validated `#[script]` application.
pub struct ScriptInput {
    /// The struct identifier (source of the derived name).
    pub ident: syn::Ident,
    /// The struct re-emitted with `#[field]` markers stripped.
    pub item: TokenStream,
    /// A migration rename that *replaces* the derived name, if given.
    pub rename: Option<LitStr>,
    /// The declared-access lists (all empty => an exclusive script).
    pub access: AccessLists,
    /// Members marked `#[field]`, recorded for the commit-6 attach router.
    pub field_members: Vec<Member>,
}

impl ScriptInput {
    /// Parse the `#[script(<attr>)] <item>` application.
    pub fn parse(attr: TokenStream, item: TokenStream) -> syn::Result<Self> {
        let (rename, access) = parse_args(attr)?;

        let mut input: DeriveInput = syn::parse2(item)?;
        if !input.generics.params.is_empty() {
            return Err(syn::Error::new_spanned(
                &input.generics,
                "#[script] does not support generic types: a script needs a single \
                 concrete type to derive a stable name and a blob column",
            ));
        }
        reject_stray_field_attr(&input.attrs, &input.ident)?;

        let field_members = match &mut input.data {
            Data::Struct(data) => strip_field_markers(data.fields.iter_mut())?,
            Data::Enum(_) | Data::Union(_) => {
                return Err(syn::Error::new_spanned(
                    &input.ident,
                    "#[script] can only be applied to a struct",
                ));
            }
        };

        Ok(Self {
            ident: input.ident.clone(),
            item: input.to_token_stream(),
            rename,
            access,
            field_members,
        })
    }
}

/// Parse `#[script(...)]` arguments into `(rename, access)`.
fn parse_args(attr: TokenStream) -> syn::Result<(Option<LitStr>, AccessLists)> {
    let mut rename = None;
    let mut access = AccessLists::default();
    if attr.is_empty() {
        return Ok((rename, access));
    }

    let metas = Punctuated::<Meta, Token![,]>::parse_terminated.parse2(attr)?;
    for meta in metas {
        match meta {
            Meta::NameValue(nv) if nv.path.is_ident("rename") => {
                if rename.is_some() {
                    return Err(syn::Error::new_spanned(&nv, "duplicate `rename`"));
                }
                rename = Some(expect_str(&nv.value, "rename")?);
            }
            Meta::List(list) if list.path.is_ident("access") => {
                access = parse_access(list.tokens)?;
            }
            other => {
                return Err(syn::Error::new_spanned(
                    other,
                    "unknown `#[script]` argument; expected `rename = \"..\"` or `access(..)`",
                ));
            }
        }
    }
    Ok((rename, access))
}

/// Parse `access(read(..), write(..), resource_read(..), resource_write(..))`.
fn parse_access(tokens: TokenStream) -> syn::Result<AccessLists> {
    let mut access = AccessLists::default();
    let entries = Punctuated::<Meta, Token![,]>::parse_terminated.parse2(tokens)?;
    for entry in entries {
        let Meta::List(list) = entry else {
            return Err(syn::Error::new_spanned(
                entry,
                "expected `read(..)`, `write(..)`, `resource_read(..)` or `resource_write(..)`",
            ));
        };
        let names = parse_name_list(&list)?;
        let slot = if list.path.is_ident("read") {
            &mut access.component_reads
        } else if list.path.is_ident("write") {
            &mut access.component_writes
        } else if list.path.is_ident("resource_read") {
            &mut access.resource_reads
        } else if list.path.is_ident("resource_write") {
            &mut access.resource_writes
        } else {
            return Err(syn::Error::new_spanned(
                &list.path,
                "unknown access axis; expected `read`, `write`, `resource_read` or `resource_write`",
            ));
        };
        if !slot.is_empty() {
            return Err(syn::Error::new_spanned(&list.path, "duplicate access axis"));
        }
        *slot = names;
    }
    Ok(access)
}

/// Parse a comma-separated list of plain paths (component/resource names).
fn parse_name_list(list: &syn::MetaList) -> syn::Result<Vec<String>> {
    let paths = Punctuated::<Path, Token![,]>::parse_terminated.parse2(list.tokens.clone())?;
    if paths.is_empty() {
        return Err(syn::Error::new_spanned(
            &list.path,
            "access axis must name at least one component or resource",
        ));
    }
    paths.iter().map(path_to_string).collect()
}

/// Render a plain path as a `::`-joined string, rejecting generic arguments.
fn path_to_string(path: &Path) -> syn::Result<String> {
    let mut out = String::new();
    if path.leading_colon.is_some() {
        out.push_str("::");
    }
    for (i, seg) in path.segments.iter().enumerate() {
        if !seg.arguments.is_none() {
            return Err(syn::Error::new_spanned(
                seg,
                "access names must be plain paths without generic arguments",
            ));
        }
        if i > 0 {
            out.push_str("::");
        }
        out.push_str(&seg.ident.to_string());
    }
    Ok(out)
}

/// Strip `#[field]` markers off each field and return the marked members.
fn strip_field_markers<'a>(
    fields: impl Iterator<Item = &'a mut Field>,
) -> syn::Result<Vec<Member>> {
    let mut marked = Vec::new();
    for (index, field) in fields.enumerate() {
        let mut is_field = false;
        for attr in &field.attrs {
            if attr.path().is_ident("field") {
                if !matches!(attr.meta, Meta::Path(_)) {
                    return Err(syn::Error::new_spanned(
                        &attr.meta,
                        "#[field] takes no arguments yet (authored-field options land in a \
                         later commit)",
                    ));
                }
                is_field = true;
            }
        }
        field.attrs.retain(|attr| !attr.path().is_ident("field"));
        if is_field {
            marked.push(match &field.ident {
                Some(ident) => Member::Named(ident.clone()),
                None => Member::Unnamed(syn::Index {
                    index: index as u32,
                    span: field.ty.span(),
                }),
            });
        }
    }
    Ok(marked)
}

/// Reject a `#[field]` written on the struct itself (it belongs on members).
fn reject_stray_field_attr(attrs: &[syn::Attribute], ident: &syn::Ident) -> syn::Result<()> {
    if attrs.iter().any(|a| a.path().is_ident("field")) {
        return Err(syn::Error::new_spanned(
            ident,
            "#[field] applies to struct members, not to the struct itself",
        ));
    }
    Ok(())
}

/// Extract a string literal from a `name = "value"` argument.
fn expect_str(expr: &Expr, arg: &str) -> syn::Result<LitStr> {
    if let Expr::Lit(ExprLit {
        lit: Lit::Str(s), ..
    }) = expr
    {
        Ok(s.clone())
    } else {
        Err(syn::Error::new_spanned(
            expr,
            format!("`{arg}` must be a string literal"),
        ))
    }
}
