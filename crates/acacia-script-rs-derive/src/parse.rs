//! Parsing and validation for `#[script]` and `#[data]`: attribute arguments,
//! the struct itself, and its `#[field]` markers.

use proc_macro2::TokenStream;
use quote::ToTokens;
use syn::parse::Parser;
use syn::punctuated::Punctuated;
use syn::{Data, DeriveInput, Field, Meta, Path, Token, Type};

mod data_args;
mod field_args;
mod presentation;

use data_args::parse_data_name;
use field_args::parse_field_args;
pub(crate) use field_args::strip_former_names;
pub use field_args::{FieldAttr, InspectorAttr, InspectorLit};
pub use presentation::Presentation;
use presentation::PresentationArgs;

/// The declared-access axes, parsed from
/// `access(read(..), write(..), resource_read(..), resource_write(..),
/// event_read(..), call_read(..), call_write(..))`. Names are recorded
/// verbatim as they were written (resolution is host-side).
///
/// The component axes carry names only: a component name may be a *sibling
/// script's* name (e.g. `test_game::Alpha`), which is not a resolvable type
/// path from this crate, so no layout claim can be derived for it. The
/// resource/event axes' grammar requires an in-scope type, so those retain the
/// written [`Path`] alongside the name and the derive emits a layout claim per
/// entry.
///
/// The call axes name script call types, which carry no name of their own:
/// each is an in-scope type whose `CallAccess` claims the derive folds into
/// the other axes.
#[derive(Default)]
pub struct AccessLists {
    pub component_reads: Vec<String>,
    pub component_writes: Vec<String>,
    pub resource_reads: Vec<ClaimedName>,
    pub resource_writes: Vec<ClaimedName>,
    /// Event streams the script reads. There is no `event_write` axis: a script
    /// publishes with `Events::send` only from world-exclusive callbacks.
    pub event_reads: Vec<ClaimedName>,
    /// Call types whose reads the script uses.
    pub call_reads: Vec<Type>,
    /// Call types whose reads and writes the script uses.
    pub call_writes: Vec<Type>,
}

/// One resource/event access entry: the name as written (the cross-boundary
/// identity string) plus the written path itself, kept so the derive can name
/// the type in a `layout_claim::<T>` expression.
pub struct ClaimedName {
    /// The `::`-joined name as written.
    pub name: String,
    /// The written path, usable as a type from the script's scope.
    pub path: Path,
}

/// One authored `#[field]` member: the field name (the key its value is
/// authored under) and its Rust type (the [`FieldValue`] impl to read it with).
pub struct FieldSpec {
    pub replicated: bool,
    pub predict: bool,
    pub interpolate: bool,
    /// The field identifier - also the TOML key the value is authored under.
    pub ident: syn::Ident,
    /// The field's declared type.
    pub ty: Type,
    /// The `#[field(..)]` inspector arguments, in the order written.
    pub attributes: Vec<FieldAttr>,
    /// The keys the field was authored under before, from
    /// `#[formerly_named(..)]`: when its own key is not authored, the
    /// first of these that is fills it.
    pub former_names: Vec<syn::LitStr>,
}

/// The parsed `#[script(...)]` arguments.
struct ScriptArgs {
    access: AccessLists,
    execution_order: i32,
    network_contract: Option<syn::LitStr>,
    presentation: Presentation,
    requires: Vec<Path>,
}

/// A fully parsed, validated `#[script]` application.
pub struct ScriptInput {
    /// The struct identifier (source of the derived name).
    pub ident: syn::Ident,
    /// The struct re-emitted with `#[field]` markers stripped.
    pub item: TokenStream,
    /// The declared-access lists (all empty => an exclusive script).
    pub access: AccessLists,
    /// The authored `execution_order(<int>)`, `0` when absent: lower runs
    /// earlier within a callback phase, negative allowed, ties broken by
    /// script type id.
    pub execution_order: i32,
    pub network_contract: Option<syn::LitStr>,
    /// How the editor presents the script: its Add Component menu placement,
    /// documentation page and icon.
    pub presentation: Presentation,
    /// The scripts and components named in `requires(..)`: attaching the
    /// script adds whichever the node lacks.
    pub requires: Vec<Path>,
    /// The script's former `<crate>::<Type>` names, from
    /// `#[formerly_named(..)]`: a scene storing it under one of them
    /// attaches this script.
    pub former_names: Vec<syn::LitStr>,
    /// Members marked `#[field]`: the authored fields the attach router reads
    /// and assigns from node-file data at attach time.
    pub fields: Vec<FieldSpec>,
}

impl ScriptInput {
    /// Parse the `#[script(<attr>)] <item>` application.
    pub fn parse(attr: TokenStream, item: TokenStream) -> syn::Result<Self> {
        let args = parse_args(attr)?;
        let parsed = parse_struct(
            item,
            "#[script]",
            "a script needs a single concrete type to derive a stable name and a blob column",
        )?;
        check_former_script_names(&parsed.former_names)?;

        Ok(Self {
            ident: parsed.ident,
            item: parsed.item,
            access: args.access,
            execution_order: args.execution_order,
            network_contract: args.network_contract,
            presentation: args.presentation,
            requires: args.requires,
            former_names: parsed.former_names,
            fields: parsed.fields,
        })
    }
}

/// A fully parsed, validated `#[data]` application.
pub struct DataInput {
    /// The struct identifier (source of the derived name).
    pub ident: syn::Ident,
    /// The canonical name `#[data(name = "..")]` gives; the derived
    /// `<crate>::<Ident>` without one.
    pub name: Option<syn::LitStr>,
    /// The struct re-emitted with `#[field]` markers stripped.
    pub item: TokenStream,
    /// Members marked `#[field]`: the authored fields deserialized from the
    /// data asset's payload.
    pub fields: Vec<FieldSpec>,
}

impl DataInput {
    /// Parse a `#[data] <item>` or `#[data(name = "..")] <item>` application.
    pub fn parse(attr: TokenStream, item: TokenStream) -> syn::Result<Self> {
        let name = parse_data_name(attr)?;
        let parsed = parse_struct(
            item,
            "#[data]",
            "a data type needs one concrete layout and a stable derived name",
        )?;
        if let Some(name) = parsed.former_names.first() {
            return Err(syn::Error::new_spanned(
                name,
                "`formerly_named` on the type requires #[script] or #[serializable]",
            ));
        }
        if let Some(field) = parsed.fields.iter().find(|field| field.replicated) {
            return Err(syn::Error::new_spanned(
                &field.ident,
                "#[replicated] requires a #[script] field",
            ));
        }
        Ok(Self {
            ident: parsed.ident,
            name,
            item: parsed.item,
            fields: parsed.fields,
        })
    }
}

/// The common struct surface shared by both author-facing attributes after
/// macro-specific argument parsing.
struct ParsedStruct {
    ident: syn::Ident,
    former_names: Vec<syn::LitStr>,
    item: TokenStream,
    fields: Vec<FieldSpec>,
}

/// Parse and validate the struct shape both attributes share, while keeping
/// each diagnostic tied to the attribute the author actually wrote.
fn parse_struct(item: TokenStream, attribute: &str, generic_reason: &str) -> syn::Result<ParsedStruct> {
    let mut input: DeriveInput = syn::parse2(item)?;
    reject_generics(&input, attribute, generic_reason)?;
    reject_stray_field_attr(&input.attrs, &input.ident)?;
    let former_names = strip_former_names(&mut input.attrs)?;
    let fields = require_struct_and_strip_fields(&mut input, attribute)?;

    Ok(ParsedStruct {
        ident: input.ident.clone(),
        former_names,
        item: input.to_token_stream(),
        fields,
    })
}

/// Reject generic inputs: registration needs one concrete type identity and
/// layout, though the author-facing reason differs for scripts and data types.
fn reject_generics(input: &DeriveInput, attribute: &str, reason: &str) -> syn::Result<()> {
    if input.generics.params.is_empty() {
        return Ok(());
    }
    Err(syn::Error::new_spanned(
        &input.generics,
        format!("{attribute} does not support generic types: {reason}"),
    ))
}

/// Require a struct and strip its member-level `#[field]` markers.
fn require_struct_and_strip_fields(input: &mut DeriveInput, attribute: &str) -> syn::Result<Vec<FieldSpec>> {
    match &mut input.data {
        Data::Struct(data) => strip_field_markers(data.fields.iter_mut()),
        Data::Enum(_) | Data::Union(_) => Err(syn::Error::new_spanned(
            &input.ident,
            format!("{attribute} can only be applied to a struct"),
        )),
    }
}

/// Parse `#[script(...)]` arguments.
fn parse_args(attr: TokenStream) -> syn::Result<ScriptArgs> {
    let mut access = AccessLists::default();
    let mut execution_order: Option<i32> = None;
    let mut network_contract = None;
    let mut presentation = PresentationArgs::default();
    let mut requires: Option<Vec<Path>> = None;

    let metas = Punctuated::<Meta, Token![,]>::parse_terminated.parse2(attr)?;
    for meta in metas {
        if presentation.accept(&meta)? {
            continue;
        }
        match meta {
            Meta::NameValue(value) if value.path.is_ident("network_contract") => {
                let syn::Expr::Lit(syn::ExprLit {
                    lit: syn::Lit::Str(name),
                    ..
                }) = value.value
                else {
                    return Err(syn::Error::new_spanned(value, "network_contract requires a string"));
                };
                if network_contract.is_some() || name.value().trim().is_empty() {
                    return Err(syn::Error::new_spanned(
                        name,
                        "network_contract requires one nonempty wire name",
                    ));
                }
                network_contract = Some(name);
            }
            Meta::List(list) if list.path.is_ident("requires") => {
                if requires.is_some() {
                    return Err(syn::Error::new_spanned(&list.path, "duplicate `requires`"));
                }
                requires = Some(parse_requires(&list)?);
            }
            Meta::List(list) if list.path.is_ident("access") => {
                access = parse_access(list.tokens)?;
            }
            Meta::List(list) if list.path.is_ident("execution_order") => {
                if execution_order.is_some() {
                    return Err(syn::Error::new_spanned(&list.path, "duplicate `execution_order`"));
                }
                execution_order = Some(parse_execution_order(&list)?);
            }
            other => {
                return Err(syn::Error::new_spanned(
                    other,
                    "unknown `#[script]` argument; expected `access(..)`, \
                     `execution_order(..)`, `network_contract`, `menu`, `menu_order`, \
                     `hide_in_menu`, `help_url`, `icon`, `selection_base` or `requires(..)`",
                ));
            }
        }
    }
    Ok(ScriptArgs {
        access,
        execution_order: execution_order.unwrap_or(0),
        network_contract,
        presentation: presentation.finish()?,
        requires: requires.unwrap_or_default(),
    })
}

/// Reject a script former name without the `<crate>::<Type>` shape every Rust
/// script name has.
fn check_former_script_names(names: &[syn::LitStr]) -> syn::Result<()> {
    let ident = |segment: &str| {
        segment
            .chars()
            .next()
            .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
            && segment.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    };
    match names.iter().find(|name| {
        !name
            .value()
            .split_once("::")
            .is_some_and(|(krate, ty)| ident(krate) && ident(ty))
    }) {
        Some(name) => Err(syn::Error::new_spanned(
            name,
            format!(
                "`formerly_named` takes the script's former names; \"{}\" is not a \
                 `<crate>::<Type>` name",
                name.value()
            ),
        )),
        None => Ok(()),
    }
}

/// Parse `requires(A, path::B, ..)`: one or more distinct script or component
/// types.
fn parse_requires(list: &syn::MetaList) -> syn::Result<Vec<Path>> {
    let paths = Punctuated::<Path, Token![,]>::parse_terminated.parse2(list.tokens.clone())?;
    if paths.is_empty() {
        return Err(syn::Error::new_spanned(
            list,
            "`requires` names one or more script or component types, e.g. `requires(Armor)`",
        ));
    }
    let mut seen = Vec::<String>::new();
    for path in &paths {
        let spelled = path.to_token_stream().to_string();
        if seen.contains(&spelled) {
            return Err(syn::Error::new_spanned(
                path,
                format!("`requires` names `{spelled}` twice"),
            ));
        }
        seen.push(spelled);
    }
    Ok(paths.into_iter().collect())
}

/// Parse `execution_order(<int>)`: a possibly-negated integer literal that fits
/// an `i32`.
fn parse_execution_order(list: &syn::MetaList) -> syn::Result<i32> {
    const USAGE: &str = "`execution_order` takes one integer literal, e.g. `execution_order(-10)`";
    let expr: syn::Expr = syn::parse2(list.tokens.clone()).map_err(|_| syn::Error::new_spanned(&list.path, USAGE))?;
    crate::syn_ext::i32_literal(&expr, USAGE, "`execution_order`")
}

/// Parse `access(read(..), write(..), resource_read(..), resource_write(..),
/// event_read(..), call_read(..), call_write(..))`.
fn parse_access(tokens: TokenStream) -> syn::Result<AccessLists> {
    let mut access = AccessLists::default();
    let entries = Punctuated::<Meta, Token![,]>::parse_terminated.parse2(tokens)?;
    for entry in entries {
        let Meta::List(list) = entry else {
            return Err(syn::Error::new_spanned(
                entry,
                "expected `read(..)`, `write(..)`, `resource_read(..)`, `resource_write(..)`, \
                 `event_read(..)`, `call_read(..)` or `call_write(..)`",
            ));
        };
        if list.path.is_ident("read") || list.path.is_ident("write") {
            let slot = if list.path.is_ident("read") {
                &mut access.component_reads
            } else {
                &mut access.component_writes
            };
            if !slot.is_empty() {
                return Err(syn::Error::new_spanned(&list.path, "duplicate access axis"));
            }
            *slot = parse_path_list(&list)?
                .iter()
                .map(path_to_string)
                .collect::<syn::Result<_>>()?;
        } else if list.path.is_ident("resource_read")
            || list.path.is_ident("resource_write")
            || list.path.is_ident("event_read")
        {
            let slot = if list.path.is_ident("resource_read") {
                &mut access.resource_reads
            } else if list.path.is_ident("resource_write") {
                &mut access.resource_writes
            } else {
                &mut access.event_reads
            };
            if !slot.is_empty() {
                return Err(syn::Error::new_spanned(&list.path, "duplicate access axis"));
            }
            *slot = parse_path_list(&list)?
                .into_iter()
                .map(|path| {
                    Ok(ClaimedName {
                        name: path_to_string(&path)?,
                        path,
                    })
                })
                .collect::<syn::Result<_>>()?;
        } else if list.path.is_ident("call_read") || list.path.is_ident("call_write") {
            let slot = if list.path.is_ident("call_read") {
                &mut access.call_reads
            } else {
                &mut access.call_writes
            };
            if !slot.is_empty() {
                return Err(syn::Error::new_spanned(&list.path, "duplicate access axis"));
            }
            *slot = parse_type_list(&list)?;
        } else {
            return Err(syn::Error::new_spanned(
                &list.path,
                "unknown access axis; expected `read`, `write`, `resource_read`, \
                 `resource_write`, `event_read`, `call_read` or `call_write`",
            ));
        }
    }
    Ok(access)
}

/// The message for an access axis that names nothing.
const EMPTY_AXIS: &str = "access axis must name at least one component, resource, event or call type";

/// Parse a comma-separated list of plain paths (component/resource/event names).
fn parse_path_list(list: &syn::MetaList) -> syn::Result<Vec<Path>> {
    let paths = Punctuated::<Path, Token![,]>::parse_terminated.parse2(list.tokens.clone())?;
    if paths.is_empty() {
        return Err(syn::Error::new_spanned(&list.path, EMPTY_AXIS));
    }
    Ok(paths.into_iter().collect())
}

/// Parse a comma-separated list of call types. A call type may carry generic
/// arguments (`CharacterController<Vec3>`), since it is named only as a type;
/// one named twice merges once, as a repeated name does.
fn parse_type_list(list: &syn::MetaList) -> syn::Result<Vec<Type>> {
    let types = Punctuated::<Type, Token![,]>::parse_terminated.parse2(list.tokens.clone())?;
    if types.is_empty() {
        return Err(syn::Error::new_spanned(&list.path, EMPTY_AXIS));
    }
    Ok(types.into_iter().collect())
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

/// Strip `#[field]` markers off each field and return the marked fields (name,
/// type and inspector arguments), for the derive to emit the authored-field
/// metadata and deserialize impl from.
fn strip_field_markers<'a>(fields: impl Iterator<Item = &'a mut Field>) -> syn::Result<Vec<FieldSpec>> {
    let mut marked = Vec::new();
    for field in fields {
        let mut is_field = false;
        let mut replicated = false;
        let mut predict = false;
        let mut interpolate = false;
        let mut attributes = Vec::new();
        let former_names = strip_former_names(&mut field.attrs)?;
        for attr in &field.attrs {
            if attr.path().is_ident("field") {
                parse_field_args(attr, &mut attributes)?;
                is_field = true;
            }
            if attr.path().is_ident("replicated") {
                if replicated {
                    return Err(syn::Error::new_spanned(attr, "duplicate #[replicated]"));
                }
                replicated = true;
                is_field = true;
                match &attr.meta {
                    Meta::Path(_) => {}
                    Meta::List(_) => attr.parse_nested_meta(|meta| {
                        let selected = if meta.path.is_ident("predict") {
                            &mut predict
                        } else if meta.path.is_ident("interpolate") {
                            &mut interpolate
                        } else {
                            return Err(meta.error("expected predict or interpolate"));
                        };
                        if *selected {
                            return Err(meta.error("repeated replication option"));
                        }
                        *selected = true;
                        Ok(())
                    })?,
                    _ => {
                        return Err(syn::Error::new_spanned(
                            attr,
                            "expected #[replicated] with optional predict and interpolate flags",
                        ));
                    }
                }
            }
        }
        field
            .attrs
            .retain(|attr| !attr.path().is_ident("field") && !attr.path().is_ident("replicated"));
        if let (false, Some(name)) = (is_field, former_names.first()) {
            return Err(syn::Error::new_spanned(name, "`formerly_named` requires #[field]"));
        }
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
                    "#[field] cannot use the reserved `__acacia` metadata name",
                ));
            }
            marked.push(FieldSpec {
                replicated,
                predict,
                interpolate,
                ident,
                ty: field.ty.clone(),
                attributes,
                former_names,
            });
        }
    }
    reject_claimed_former_names(&marked)?;
    Ok(marked)
}

/// Reject a `formerly_named` key that a field's own name or another field's
/// former key already claims: an authored value under it would fill two fields.
fn reject_claimed_former_names(fields: &[FieldSpec]) -> syn::Result<()> {
    for (index, field) in fields.iter().enumerate() {
        for name in &field.former_names {
            let value = name.value();
            let claimed_by_name = fields.iter().any(|other| other.ident == value);
            let claimed_by_former = fields[..index]
                .iter()
                .any(|other| other.former_names.iter().any(|former| former.value() == value));
            if claimed_by_name || claimed_by_former {
                return Err(syn::Error::new_spanned(
                    name,
                    format!("the authored key \"{value}\" is already a field's own or former key"),
                ));
            }
        }
    }
    Ok(())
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
#[path = "tests/parse/mod.rs"]
mod tests;
