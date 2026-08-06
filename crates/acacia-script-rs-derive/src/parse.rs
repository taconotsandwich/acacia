//! Parsing and validation for `#[script]`: the `#[script(...)]` access grammar,
//! the struct itself, and its `#[field]` markers.

use proc_macro2::TokenStream;
use quote::ToTokens;
use syn::parse::Parser;
use syn::punctuated::Punctuated;
use syn::{Data, DeriveInput, Field, Meta, Path, Token, Type};

/// The declared-access axes, parsed from
/// `access(read(..), write(..), resource_read(..), resource_write(..),
/// event_read(..))`. Names are recorded verbatim as they were written
/// (resolution is host-side).
#[derive(Default)]
pub struct AccessLists {
    pub component_reads: Vec<String>,
    pub component_writes: Vec<String>,
    pub resource_reads: Vec<String>,
    pub resource_writes: Vec<String>,
    /// Event streams the script reads. There is no `event_write` axis: a script
    /// observes engine events, it does not publish them.
    pub event_reads: Vec<String>,
}

/// One authored `#[field]` member: the field name (the key its value is
/// authored under) and its Rust type (the [`FieldValue`] impl to read it with).
pub struct FieldSpec {
    /// The field identifier - also the TOML key the value is authored under.
    pub ident: syn::Ident,
    /// The field's declared type.
    pub ty: Type,
}

/// A fully parsed, validated `#[script]` application.
pub struct ScriptInput {
    /// The struct identifier (source of the derived name).
    pub ident: syn::Ident,
    /// The struct re-emitted with `#[field]` markers stripped.
    pub item: TokenStream,
    /// The declared-access lists (all empty => an exclusive script).
    pub access: AccessLists,
    /// Members marked `#[field]`: the authored fields the attach router reads
    /// and assigns from node-file data at attach time.
    pub fields: Vec<FieldSpec>,
}

impl ScriptInput {
    /// Parse the `#[script(<attr>)] <item>` application.
    pub fn parse(attr: TokenStream, item: TokenStream) -> syn::Result<Self> {
        let access = parse_args(attr)?;

        let mut input: DeriveInput = syn::parse2(item)?;
        if !input.generics.params.is_empty() {
            return Err(syn::Error::new_spanned(
                &input.generics,
                "#[script] does not support generic types: a script needs a single \
                 concrete type to derive a stable name and a blob column",
            ));
        }
        reject_stray_field_attr(&input.attrs, &input.ident)?;

        let fields = match &mut input.data {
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
            access,
            fields,
        })
    }
}

/// Parse `#[script(...)]` arguments.
fn parse_args(attr: TokenStream) -> syn::Result<AccessLists> {
    let mut access = AccessLists::default();
    if attr.is_empty() {
        return Ok(access);
    }

    let metas = Punctuated::<Meta, Token![,]>::parse_terminated.parse2(attr)?;
    for meta in metas {
        match meta {
            Meta::List(list) if list.path.is_ident("access") => {
                access = parse_access(list.tokens)?;
            }
            other => {
                return Err(syn::Error::new_spanned(
                    other,
                    "unknown `#[script]` argument; expected `access(..)`",
                ));
            }
        }
    }
    Ok(access)
}

/// Parse `access(read(..), write(..), resource_read(..), resource_write(..),
/// event_read(..))`.
fn parse_access(tokens: TokenStream) -> syn::Result<AccessLists> {
    let mut access = AccessLists::default();
    let entries = Punctuated::<Meta, Token![,]>::parse_terminated.parse2(tokens)?;
    for entry in entries {
        let Meta::List(list) = entry else {
            return Err(syn::Error::new_spanned(
                entry,
                "expected `read(..)`, `write(..)`, `resource_read(..)`, `resource_write(..)` or \
                 `event_read(..)`",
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
        } else if list.path.is_ident("event_read") {
            &mut access.event_reads
        } else {
            return Err(syn::Error::new_spanned(
                &list.path,
                "unknown access axis; expected `read`, `write`, `resource_read`, \
                 `resource_write` or `event_read`",
            ));
        };
        if !slot.is_empty() {
            return Err(syn::Error::new_spanned(&list.path, "duplicate access axis"));
        }
        *slot = names;
    }
    Ok(access)
}

/// Parse a comma-separated list of plain paths (component/resource/event names).
fn parse_name_list(list: &syn::MetaList) -> syn::Result<Vec<String>> {
    let paths = Punctuated::<Path, Token![,]>::parse_terminated.parse2(list.tokens.clone())?;
    if paths.is_empty() {
        return Err(syn::Error::new_spanned(
            &list.path,
            "access axis must name at least one component, resource or event",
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

/// Strip `#[field]` markers off each field and return the marked fields (name +
/// type), for the derive to emit the authored-field deserialize impl from.
fn strip_field_markers<'a>(
    fields: impl Iterator<Item = &'a mut Field>,
) -> syn::Result<Vec<FieldSpec>> {
    let mut marked = Vec::new();
    for field in fields {
        let mut is_field = false;
        for attr in &field.attrs {
            if attr.path().is_ident("field") {
                if !matches!(attr.meta, Meta::Path(_)) {
                    return Err(syn::Error::new_spanned(
                        &attr.meta,
                        "#[field] takes no arguments",
                    ));
                }
                is_field = true;
            }
        }
        field.attrs.retain(|attr| !attr.path().is_ident("field"));
        if is_field {
            // Authored field values are keyed by name, so a `#[field]` needs one.
            let ident = field.ident.clone().ok_or_else(|| {
                syn::Error::new_spanned(
                    &field.ty,
                    "#[field] requires a named field: authored values are keyed by field name",
                )
            })?;
            if ident == "__acacia" {
                return Err(syn::Error::new_spanned(
                    &ident,
                    "#[field] cannot use the reserved `__acacia` script metadata name",
                ));
            }
            marked.push(FieldSpec {
                ident,
                ty: field.ty.clone(),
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

#[cfg(test)]
mod tests {
    use super::*;
    use quote::quote;

    #[test]
    fn reserved_script_metadata_field_is_rejected() {
        let result = ScriptInput::parse(
            TokenStream::new(),
            quote! {
                struct BadScript {
                    #[field]
                    __acacia: bool,
                }
            },
        );
        let error = match result {
            Err(error) => error,
            Ok(_) => panic!("reserved metadata field must fail"),
        };

        assert!(error.to_string().contains("reserved `__acacia`"));
    }
}
