//! Parsing for the `#[node_component(...)]` helper attribute.
//!
//! The vocabulary is exactly what the hand-written descriptors demonstrate a
//! need for: a container spells its stable key, schema name, display name,
//! category, classification and dimension; a field spells its wire name, its
//! display name, its missing-key default, whether it is authored at all, and
//! any inspector attribute markers.

use syn::spanned::Spanned;
use syn::{Attribute, Data, DeriveInput, Expr, Field, Fields, Ident, LitStr, Path, Result};

use super::naming;

const ATTRIBUTE: &str = "node_component";

pub struct ContainerAttrs {
    /// The stable descriptor key; the UUIDv5 seed for `DescriptorId` and every
    /// `FieldId`, so it is required and never inferred.
    pub key: LitStr,
    pub name: String,
    pub display_name: String,
    /// The `ComponentCategory` variant, spelled as the expression that follows
    /// `ComponentCategory::`. A payload-free variant is a bare name such as
    /// `Rendering`; a domain that files its components under its own heading
    /// spells the payload it carries, as in `Custom("terrain".to_string())`.
    pub category: Expr,
    pub classification: Ident,
    pub dimension: Ident,
}

pub struct FieldAttrs {
    pub ident: Ident,
    pub ty: syn::Type,
    /// The authored table key. Absent `rename` keeps the Rust field name, which
    /// is what the serde-backed descriptors use.
    pub wire_name: String,
    pub display_name: String,
    pub default: Option<Expr>,
    pub skip: bool,
    pub attributes: Vec<LitStr>,
    /// The `DescriptorFieldGroup` adapter for a field that occupies several
    /// authored keys. Absent leaves the field on the single key its type's
    /// `DescriptorField` describes.
    pub group: Option<Path>,
}

pub fn parse_container(input: &DeriveInput) -> Result<ContainerAttrs> {
    let mut key: Option<LitStr> = None;
    let mut name: Option<LitStr> = None;
    let mut display_name: Option<LitStr> = None;
    let mut category: Option<Expr> = None;
    let mut classification: Option<Ident> = None;
    let mut dimension: Option<Ident> = None;

    for attr in attributes_named(&input.attrs) {
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("key") {
                key = Some(meta.value()?.parse()?);
            } else if meta.path.is_ident("name") {
                name = Some(meta.value()?.parse()?);
            } else if meta.path.is_ident("display") {
                display_name = Some(meta.value()?.parse()?);
            } else if meta.path.is_ident("category") {
                category = Some(meta.value()?.parse()?);
            } else if meta.path.is_ident("classification") {
                classification = Some(meta.value()?.parse()?);
            } else if meta.path.is_ident("dimension") {
                dimension = Some(meta.value()?.parse()?);
            } else {
                return Err(meta.error(
                    "unsupported node_component container option; \
                     expected key, name, display, category, classification or dimension",
                ));
            }
            Ok(())
        })?;
    }

    let Some(key) = key else {
        return Err(syn::Error::new(
            input.ident.span(),
            "NodeComponent requires #[node_component(key = \"...\")]: the descriptor \
             key is the stable UUIDv5 seed and is never inferred from the type name",
        ));
    };

    let Some(category) = category else {
        return Err(syn::Error::new(
            input.ident.span(),
            "NodeComponent requires #[node_component(category = ...)]: a ComponentCategory \
             variant such as Rendering, Physics or Custom(\"terrain\".to_string())",
        ));
    };

    let name = name.map_or_else(|| input.ident.to_string(), |name| name.value());
    let display_name = display_name.map_or_else(
        || naming::component_display_name(&name),
        |display| display.value(),
    );
    let classification =
        classification.unwrap_or_else(|| Ident::new("authoring", input.ident.span()));
    let dimension = dimension.unwrap_or_else(|| Ident::new("Any", input.ident.span()));

    check_classification(&classification)?;
    check_dimension(&dimension)?;

    Ok(ContainerAttrs {
        key,
        name,
        display_name,
        category,
        classification,
        dimension,
    })
}

pub fn parse_fields(input: &DeriveInput) -> Result<Vec<FieldAttrs>> {
    let Data::Struct(data) = &input.data else {
        return Err(syn::Error::new(
            input.ident.span(),
            "NodeComponent describes a struct's field list; enums and unions have no fields to describe",
        ));
    };
    let Fields::Named(fields) = &data.fields else {
        return Err(syn::Error::new(
            data.fields.span(),
            "NodeComponent requires named fields: descriptor field names come from them",
        ));
    };
    fields.named.iter().map(parse_field).collect()
}

fn parse_field(field: &Field) -> Result<FieldAttrs> {
    let ident = field
        .ident
        .clone()
        .expect("named fields always carry an identifier");

    let mut rename: Option<LitStr> = None;
    let mut display_name: Option<LitStr> = None;
    let mut default: Option<Expr> = None;
    let mut skip = false;
    let mut attributes: Vec<LitStr> = Vec::new();
    let mut group: Option<Path> = None;

    for attr in attributes_named(&field.attrs) {
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("rename") {
                rename = Some(meta.value()?.parse()?);
            } else if meta.path.is_ident("display") {
                display_name = Some(meta.value()?.parse()?);
            } else if meta.path.is_ident("default") {
                default = Some(meta.value()?.parse()?);
            } else if meta.path.is_ident("skip") {
                skip = true;
            } else if meta.path.is_ident("attribute") {
                attributes.push(meta.value()?.parse()?);
            } else if meta.path.is_ident("group") {
                group = Some(meta.value()?.parse()?);
            } else {
                return Err(meta.error(
                    "unsupported node_component field option; \
                     expected rename, display, default, skip, attribute or group",
                ));
            }
            Ok(())
        })?;
    }

    if skip && !attributes.is_empty() {
        return Err(syn::Error::new(
            ident.span(),
            "a skipped field is absent from the descriptor, so it cannot carry attributes",
        ));
    }

    if group.is_some() {
        if skip {
            return Err(syn::Error::new(
                ident.span(),
                "a skipped field is absent from the descriptor, so it has no group to describe it",
            ));
        }
        if !attributes.is_empty() {
            return Err(syn::Error::new(
                ident.span(),
                "a group describes each of its keys, attributes included, so the field \
                 cannot spell attributes of its own",
            ));
        }
        if default.is_some() {
            return Err(syn::Error::new(
                ident.span(),
                "a group's authored default comes from the per-key defaults in its decoder, \
                 so the field cannot spell one of its own",
            ));
        }
    }

    let wire_name = rename.map_or_else(|| ident.to_string(), |rename| rename.value());
    let display_name =
        display_name.map_or_else(|| naming::humanize(&wire_name), |display| display.value());

    Ok(FieldAttrs {
        ident,
        ty: field.ty.clone(),
        wire_name,
        display_name,
        default,
        skip,
        attributes,
        group,
    })
}

fn attributes_named(attrs: &[Attribute]) -> impl Iterator<Item = &Attribute> {
    attrs.iter().filter(|attr| attr.path().is_ident(ATTRIBUTE))
}

fn check_classification(classification: &Ident) -> Result<()> {
    match classification.to_string().as_str() {
        "authoring" | "hidden_serializable" => Ok(()),
        other => Err(syn::Error::new(
            classification.span(),
            format!(
                "unsupported classification '{other}'; expected authoring or hidden_serializable"
            ),
        )),
    }
}

fn check_dimension(dimension: &Ident) -> Result<()> {
    match dimension.to_string().as_str() {
        "Any" | "Requires2D" | "Requires3D" => Ok(()),
        other => Err(syn::Error::new(
            dimension.span(),
            format!("unsupported dimension '{other}'; expected Any, Requires2D or Requires3D"),
        )),
    }
}

#[cfg(test)]
#[path = "../tests/node_component/attrs/mod.rs"]
mod tests;
