//! Parsing and validation for `#[script]` and `#[data]`: attribute arguments,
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
///
/// The component axes carry names only: a component name may be a *sibling
/// script's* name (e.g. `test_game::Alpha`), which is not a resolvable type
/// path from this crate, so no layout claim can be derived for it. The
/// resource/event axes' grammar requires an in-scope type, so those retain the
/// written [`Path`] alongside the name and the derive emits a layout claim per
/// entry.
#[derive(Default)]
pub struct AccessLists {
    pub component_reads: Vec<String>,
    pub component_writes: Vec<String>,
    pub resource_reads: Vec<ClaimedName>,
    pub resource_writes: Vec<ClaimedName>,
    /// Event streams the script reads. There is no `event_write` axis: a script
    /// observes engine events, it does not publish them.
    pub event_reads: Vec<ClaimedName>,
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
}

/// Where a script sits in the Add Component menu, from
/// `#[script(menu = "Group/Name", menu_order = <int>)]` or
/// `#[script(hide_in_menu)]`.
#[derive(Default)]
pub struct MenuPlacement {
    /// The authored `menu` path; `None` leaves the script under its type name
    /// in the Scripting group.
    pub path: Option<syn::LitStr>,
    /// The authored `menu_order`, `0` when absent: lower sorts first within
    /// its group.
    pub order: i32,
    /// `hide_in_menu`: the script is left out of the menu but still attaches,
    /// serializes and shows in the inspector.
    pub hidden: bool,
}

/// The parsed `#[script(...)]` arguments.
struct ScriptArgs {
    access: AccessLists,
    execution_order: i32,
    network_contract: Option<syn::LitStr>,
    menu: MenuPlacement,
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
    /// Where the script sits in the Add Component menu.
    pub menu: MenuPlacement,
    /// The scripts and components named in `requires(..)`: attaching the
    /// script adds whichever the node lacks.
    pub requires: Vec<Path>,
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

        Ok(Self {
            ident: parsed.ident,
            item: parsed.item,
            access: args.access,
            execution_order: args.execution_order,
            network_contract: args.network_contract,
            menu: args.menu,
            requires: args.requires,
            fields: parsed.fields,
        })
    }
}

/// A fully parsed, validated `#[data]` application.
pub struct DataInput {
    /// The struct identifier (source of the derived name).
    pub ident: syn::Ident,
    /// The struct re-emitted with `#[field]` markers stripped.
    pub item: TokenStream,
    /// Members marked `#[field]`: the authored fields deserialized from the
    /// data asset's payload.
    pub fields: Vec<FieldSpec>,
}

impl DataInput {
    /// Parse the argument-free `#[data] <item>` application.
    pub fn parse(attr: TokenStream, item: TokenStream) -> syn::Result<Self> {
        if !attr.is_empty() {
            return Err(syn::Error::new_spanned(
                attr,
                "#[data] takes no arguments: a data type declares no access and runs in no stage",
            ));
        }

        let parsed = parse_struct(
            item,
            "#[data]",
            "a data type needs one concrete layout and a stable derived name",
        )?;
        if let Some(field) = parsed.fields.iter().find(|field| field.replicated) {
            return Err(syn::Error::new_spanned(
                &field.ident,
                "#[replicated] requires a #[script] field",
            ));
        }
        Ok(Self {
            ident: parsed.ident,
            item: parsed.item,
            fields: parsed.fields,
        })
    }
}

/// The common struct surface shared by both author-facing attributes after
/// macro-specific argument parsing.
struct ParsedStruct {
    ident: syn::Ident,
    item: TokenStream,
    fields: Vec<FieldSpec>,
}

/// Parse and validate the struct shape both attributes share, while keeping
/// each diagnostic tied to the attribute the author actually wrote.
fn parse_struct(
    item: TokenStream,
    attribute: &str,
    generic_reason: &str,
) -> syn::Result<ParsedStruct> {
    let mut input: DeriveInput = syn::parse2(item)?;
    reject_generics(&input, attribute, generic_reason)?;
    reject_stray_field_attr(&input.attrs, &input.ident)?;
    let fields = require_struct_and_strip_fields(&mut input, attribute)?;

    Ok(ParsedStruct {
        ident: input.ident.clone(),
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
fn require_struct_and_strip_fields(
    input: &mut DeriveInput,
    attribute: &str,
) -> syn::Result<Vec<FieldSpec>> {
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
    let mut menu = MenuPlacement::default();
    let mut menu_order: Option<i32> = None;
    let mut hide_in_menu: Option<Path> = None;
    let mut requires: Option<Vec<Path>> = None;

    let metas = Punctuated::<Meta, Token![,]>::parse_terminated.parse2(attr)?;
    for meta in metas {
        match meta {
            Meta::NameValue(value) if value.path.is_ident("network_contract") => {
                let syn::Expr::Lit(syn::ExprLit {
                    lit: syn::Lit::Str(name),
                    ..
                }) = value.value
                else {
                    return Err(syn::Error::new_spanned(
                        value,
                        "network_contract requires a string",
                    ));
                };
                if network_contract.is_some() || name.value().trim().is_empty() {
                    return Err(syn::Error::new_spanned(
                        name,
                        "network_contract requires one nonempty wire name",
                    ));
                }
                network_contract = Some(name);
            }
            Meta::NameValue(value) if value.path.is_ident("menu") => {
                if menu.path.is_some() {
                    return Err(syn::Error::new_spanned(&value.path, "duplicate `menu`"));
                }
                let syn::Expr::Lit(syn::ExprLit {
                    lit: syn::Lit::Str(path),
                    ..
                }) = value.value
                else {
                    return Err(syn::Error::new_spanned(
                        value,
                        "`menu` takes a string, e.g. `menu = \"Gameplay/Health\"`",
                    ));
                };
                if let Some(reason) = menu_path_error(&path.value()) {
                    return Err(syn::Error::new_spanned(
                        path,
                        format!("`menu` path is invalid: {reason}"),
                    ));
                }
                menu.path = Some(path);
            }
            Meta::NameValue(value) if value.path.is_ident("menu_order") => {
                if menu_order.is_some() {
                    return Err(syn::Error::new_spanned(
                        &value.path,
                        "duplicate `menu_order`",
                    ));
                }
                menu_order = Some(int_literal(
                    &value.value,
                    "`menu_order` takes one integer literal, e.g. `menu_order = 10`",
                    "`menu_order`",
                )?);
            }
            Meta::Path(path) if path.is_ident("hide_in_menu") => {
                if hide_in_menu.is_some() {
                    return Err(syn::Error::new_spanned(path, "duplicate `hide_in_menu`"));
                }
                hide_in_menu = Some(path);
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
                    return Err(syn::Error::new_spanned(
                        &list.path,
                        "duplicate `execution_order`",
                    ));
                }
                execution_order = Some(parse_execution_order(&list)?);
            }
            other => {
                return Err(syn::Error::new_spanned(
                    other,
                    "unknown `#[script]` argument; expected `access(..)`, \
                     `execution_order(..)`, `network_contract`, `menu`, `menu_order`, \
                     `hide_in_menu` or `requires(..)`",
                ));
            }
        }
    }
    if let Some(hide) = hide_in_menu {
        if menu.path.is_some() {
            return Err(syn::Error::new_spanned(
                hide,
                "`hide_in_menu` leaves the script out of the Add Component menu, so it \
                 cannot also name a `menu` path",
            ));
        }
        menu.hidden = true;
    }
    menu.order = menu_order.unwrap_or(0);
    Ok(ScriptArgs {
        access,
        execution_order: execution_order.unwrap_or(0),
        network_contract,
        menu,
        requires: requires.unwrap_or_default(),
    })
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

/// Why `path` is not an Add Component menu path (one or more `/`-separated
/// segments, each nonempty and unpadded), or `None` when it is one. The C#
/// generator applies the same rule to `[AddComponentMenu]`.
fn menu_path_error(path: &str) -> Option<&'static str> {
    if path.split('/').any(|segment| segment.trim().is_empty()) {
        return Some("every `/`-separated segment must be nonempty");
    }
    if path.split('/').any(|segment| segment.trim() != segment) {
        return Some("segments must not start or end with whitespace");
    }
    None
}

/// Parse `execution_order(<int>)`: a possibly-negated integer literal that fits
/// an `i32`.
fn parse_execution_order(list: &syn::MetaList) -> syn::Result<i32> {
    const USAGE: &str = "`execution_order` takes one integer literal, e.g. `execution_order(-10)`";
    let expr: syn::Expr =
        syn::parse2(list.tokens.clone()).map_err(|_| syn::Error::new_spanned(&list.path, USAGE))?;
    int_literal(&expr, USAGE, "`execution_order`")
}

/// Read a possibly-negated integer literal that fits an `i32`. `usage` is the
/// error for any other expression; `name` names the argument when the value
/// overflows.
fn int_literal(expr: &syn::Expr, usage: &str, name: &str) -> syn::Result<i32> {
    let (negated, lit) = match expr {
        syn::Expr::Lit(lit) => (false, lit),
        syn::Expr::Unary(syn::ExprUnary {
            op: syn::UnOp::Neg(_),
            expr,
            ..
        }) => match expr.as_ref() {
            syn::Expr::Lit(lit) => (true, lit),
            _ => return Err(syn::Error::new_spanned(expr, usage)),
        },
        _ => return Err(syn::Error::new_spanned(expr, usage)),
    };
    let syn::Lit::Int(int) = &lit.lit else {
        return Err(syn::Error::new_spanned(lit, usage));
    };
    let magnitude: i64 = int.base10_parse()?;
    let value = if negated { -magnitude } else { magnitude };
    i32::try_from(value).map_err(|_| {
        syn::Error::new_spanned(int, format!("{name} must fit in a 32-bit signed integer"))
    })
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
        } else {
            return Err(syn::Error::new_spanned(
                &list.path,
                "unknown access axis; expected `read`, `write`, `resource_read`, \
                 `resource_write` or `event_read`",
            ));
        }
    }
    Ok(access)
}

/// Parse a comma-separated list of plain paths (component/resource/event names).
fn parse_path_list(list: &syn::MetaList) -> syn::Result<Vec<Path>> {
    let paths = Punctuated::<Path, Token![,]>::parse_terminated.parse2(list.tokens.clone())?;
    if paths.is_empty() {
        return Err(syn::Error::new_spanned(
            &list.path,
            "access axis must name at least one component, resource or event",
        ));
    }
    Ok(paths.into_iter().collect())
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
        let mut replicated = false;
        let mut predict = false;
        let mut interpolate = false;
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
                        ))
                    }
                }
            }
        }
        field
            .attrs
            .retain(|attr| !attr.path().is_ident("field") && !attr.path().is_ident("replicated"));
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
#[path = "tests/parse/mod.rs"]
mod tests;
