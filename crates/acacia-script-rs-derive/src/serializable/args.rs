//! Parsing and validation for `#[serializable]`: the type's arguments, its stored fields or
//! enum members, and the managed generator's rules with its error ids.

use proc_macro2::{Span, TokenStream};
use quote::ToTokens;
use syn::ext::IdentExt;
use syn::punctuated::Punctuated;
use syn::spanned::Spanned;
use syn::{Data, DeriveInput, Fields, LitStr, Meta, Token, Type};

use crate::parse::{int_literal, parse_former_names};

use super::shape::nested_list;

const ARGUMENTS: &str = "`#[serializable]` takes `name = \"..\"`, `version = <int>`, \
     `formerly_named(\"..\")`, `rename_all = \"camelCase\" | \"PascalCase\"` and `reference`";

/// A parsed `#[serializable]` item.
pub struct Serializable {
    /// The item with the field and member markers stripped.
    pub item: TokenStream,
    pub ident: syn::Ident,
    pub name: Option<LitStr>,
    pub former_names: Vec<LitStr>,
    pub version: i32,
    pub shape: Shape,
}

/// What the type stores.
pub enum Shape {
    /// A struct: its stored fields in UTF-8 key order.
    Object(Vec<StoredField>),
    /// A unit enum: its members in declaration order.
    Enum(Vec<Member>),
    /// A reference contract: its implementations in variant order.
    Reference(Vec<Implementation>),
}

/// One implementation of a reference contract: a variant holding one object type.
pub struct Implementation {
    pub ident: syn::Ident,
    pub ty: Type,
}

/// One stored field of a struct.
pub struct StoredField {
    pub ident: syn::Ident,
    pub key: String,
    pub ty: Type,
    pub former_names: Vec<LitStr>,
    pub via_serde: bool,
    /// The field's position among the stored fields as declared.
    pub order: usize,
}

/// One member of a unit enum.
pub struct Member {
    pub ident: syn::Ident,
    pub former_names: Vec<LitStr>,
}

/// How field identifiers become keys.
#[derive(Clone, Copy)]
enum Rename {
    AsWritten,
    Camel,
    Pascal,
}

#[derive(Default)]
struct TypeArgs {
    name: Option<LitStr>,
    version: Option<(i32, Span)>,
    former_names: Vec<LitStr>,
    rename: Option<(Rename, Span)>,
    reference: Option<Span>,
}

impl Serializable {
    pub fn parse(attr: TokenStream, item: TokenStream) -> syn::Result<Self> {
        let args = parse_args(attr)?;
        let mut input: DeriveInput = syn::parse2(item)?;
        let owner = args
            .name
            .as_ref()
            .map_or_else(|| input.ident.to_string(), LitStr::value);
        if !input.generics.params.is_empty() {
            return Err(unstorable(
                &input.generics,
                &owner,
                "a generic type has no codec",
            ));
        }
        let version = match args.version {
            Some((version, span)) if version < 1 => {
                return Err(syn::Error::new(
                    span,
                    unstorable_message(&owner, "the type's version must be at least 1"),
                ));
            }
            Some((version, _)) => version,
            None => 1,
        };
        let rename = args.rename.map_or(Rename::AsWritten, |(rename, _)| rename);
        let shape = match (&mut input.data, args.reference) {
            (Data::Enum(data), Some(_)) => {
                reject_object_arguments(
                    &args,
                    "a reference contract takes only `name`: its implementations store the fields",
                )?;
                Shape::Reference(implementations(data, &owner)?)
            }
            (_, Some(span)) => {
                return Err(syn::Error::new(
                    span,
                    "`reference` marks an enum whose variants each hold one implementation",
                ));
            }
            (Data::Struct(data), None) => {
                Shape::Object(stored_fields(&mut data.fields, rename, &owner)?)
            }
            (Data::Enum(data), None) => {
                reject_object_arguments(
                    &args,
                    "an enum takes only `name`: it stores member names, not fields",
                )?;
                Shape::Enum(members(data, &owner)?)
            }
            (Data::Union(_), None) => {
                return Err(unstorable(&input.ident, &owner, "a union has no codec"));
            }
        };
        Ok(Self {
            item: input.to_token_stream(),
            ident: input.ident,
            name: args.name,
            former_names: args.former_names,
            version,
            shape,
        })
    }
}

fn parse_args(attr: TokenStream) -> syn::Result<TypeArgs> {
    let entries =
        syn::parse::Parser::parse2(Punctuated::<Meta, Token![,]>::parse_terminated, attr)?;
    let mut args = TypeArgs::default();
    for entry in &entries {
        let key = entry
            .path()
            .get_ident()
            .map(ToString::to_string)
            .unwrap_or_default();
        match (key.as_str(), entry) {
            ("name", Meta::NameValue(value)) => {
                let name = string_value(&value.value, "name")?;
                if name.value().is_empty() {
                    return Err(syn::Error::new_spanned(&name, "`name` must not be empty"));
                }
                set_once(&mut args.name, name, entry)?;
            }
            ("version", Meta::NameValue(value)) => {
                let usage = "`version` takes an integer, e.g. `version = 2`";
                let version = (
                    int_literal(&value.value, usage, "version")?,
                    value.value.span(),
                );
                set_once(&mut args.version, version, entry)?;
            }
            ("formerly_named", Meta::List(_)) => parse_former_names(entry, &mut args.former_names)?,
            ("reference", Meta::Path(path)) => set_once(&mut args.reference, path.span(), entry)?,
            ("rename_all", Meta::NameValue(value)) => {
                let rule = string_value(&value.value, "rename_all")?;
                let rename = match rule.value().as_str() {
                    "camelCase" => Rename::Camel,
                    "PascalCase" => Rename::Pascal,
                    _ => {
                        return Err(syn::Error::new_spanned(
                            &rule,
                            "`rename_all` takes \"camelCase\" or \"PascalCase\"",
                        ));
                    }
                };
                set_once(&mut args.rename, (rename, rule.span()), entry)?;
            }
            _ => return Err(syn::Error::new_spanned(entry, ARGUMENTS)),
        }
    }
    Ok(args)
}

fn set_once<T>(slot: &mut Option<T>, value: T, entry: &Meta) -> syn::Result<()> {
    if slot.is_some() {
        let name = entry.path().to_token_stream().to_string();
        return Err(syn::Error::new_spanned(
            entry.path(),
            format!("duplicate `{name}`"),
        ));
    }
    *slot = Some(value);
    Ok(())
}

fn string_value(expr: &syn::Expr, name: &str) -> syn::Result<LitStr> {
    match expr {
        syn::Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Str(text),
            ..
        }) => Ok(text.clone()),
        _ => Err(syn::Error::new_spanned(
            expr,
            format!("`{name}` takes a string literal"),
        )),
    }
}

/// An enum stores member names, and a reference contract its implementations' fields: neither
/// has a version, former type names or keys of its own.
fn reject_object_arguments(args: &TypeArgs, message: &str) -> syn::Result<()> {
    if let Some((_, span)) = args.version {
        return Err(syn::Error::new(span, message));
    }
    if let Some((_, span)) = args.rename {
        return Err(syn::Error::new(span, message));
    }
    if let Some(name) = args.former_names.first() {
        return Err(syn::Error::new_spanned(name, message));
    }
    Ok(())
}

/// The stored fields in UTF-8 key order, with their markers stripped from the item.
fn stored_fields(
    fields: &mut Fields,
    rename: Rename,
    owner: &str,
) -> syn::Result<Vec<StoredField>> {
    if let Fields::Unnamed(unnamed) = fields {
        return Err(unstorable(
            unnamed,
            owner,
            "the fields need names to be stored by key",
        ));
    }
    let mut stored = Vec::new();
    for field in fields.iter_mut() {
        let markers = FieldMarkers::strip(&mut field.attrs)?;
        if markers.non_serialized {
            continue;
        }
        let Some(ident) = field.ident.clone() else {
            continue;
        };
        let key = match markers.key {
            Some(key) => key.value(),
            None => renamed(&ident.unraw().to_string(), rename),
        };
        if key.starts_with('$') {
            return Err(syn::Error::new_spanned(
                &ident,
                format!("the key \"{key}\" starts with '$', which is reserved"),
            ));
        }
        if !markers.via_serde
            && let Some(list) = nested_list(&field.ty)
        {
            return Err(unsupported(&field.ty, &ident, owner, list));
        }
        stored.push(StoredField {
            ident,
            key,
            ty: field.ty.clone(),
            former_names: markers.former_names,
            via_serde: markers.via_serde,
            order: stored.len(),
        });
    }
    reject_duplicate_keys(&stored)?;
    check_claims(
        stored
            .iter()
            .map(|field| (field.key.as_str(), &field.former_names)),
        "field",
    )?;
    stored.sort_by(|left, right| left.key.cmp(&right.key));
    Ok(stored)
}

#[derive(Default)]
struct FieldMarkers {
    former_names: Vec<LitStr>,
    key: Option<LitStr>,
    non_serialized: bool,
    via_serde: bool,
}

impl FieldMarkers {
    /// Reads and removes a field's `#[formerly_named(..)]`, `#[key = ".."]`,
    /// `#[non_serialized]` and `#[via_serde]`.
    fn strip(attrs: &mut Vec<syn::Attribute>) -> syn::Result<Self> {
        let mut markers = Self::default();
        let mut marked = None;
        for attr in attrs.iter() {
            let Some(name) = attr.path().get_ident().map(ToString::to_string) else {
                continue;
            };
            match (name.as_str(), &attr.meta) {
                ("formerly_named", meta) => parse_former_names(meta, &mut markers.former_names)?,
                ("key", Meta::NameValue(value)) => {
                    let key = string_value(&value.value, "key")?;
                    if key.value().is_empty() {
                        return Err(syn::Error::new_spanned(&key, "`key` must not be empty"));
                    }
                    set_once(&mut markers.key, key, &attr.meta)?;
                }
                ("non_serialized", Meta::Path(_)) => flag(&mut markers.non_serialized, attr)?,
                ("via_serde", Meta::Path(_)) => flag(&mut markers.via_serde, attr)?,
                ("key" | "non_serialized" | "via_serde", _) => {
                    return Err(syn::Error::new_spanned(
                        attr,
                        "expected `#[key = \"..\"]`, `#[non_serialized]` or `#[via_serde]`",
                    ));
                }
                _ => continue,
            }
            marked.get_or_insert(attr.path().clone());
        }
        let other = !markers.former_names.is_empty() || markers.key.is_some() || markers.via_serde;
        if markers.non_serialized && other {
            return Err(syn::Error::new_spanned(
                marked,
                "a `#[non_serialized]` field takes no other serialization attribute",
            ));
        }
        attrs.retain(|attr| {
            !["formerly_named", "key", "non_serialized", "via_serde"]
                .iter()
                .any(|name| attr.path().is_ident(name))
        });
        Ok(markers)
    }
}

fn flag(slot: &mut bool, attr: &syn::Attribute) -> syn::Result<()> {
    if *slot {
        return Err(syn::Error::new_spanned(attr, "duplicate attribute"));
    }
    *slot = true;
    Ok(())
}

fn renamed(ident: &str, rename: Rename) -> String {
    let mut key = String::with_capacity(ident.len());
    let mut upper = matches!(rename, Rename::Pascal);
    for character in ident.chars() {
        match (rename, character) {
            (Rename::AsWritten, _) => key.push(character),
            (_, '_') if !key.is_empty() => upper = true,
            (_, '_') => key.push(character),
            _ if upper => {
                key.extend(character.to_uppercase());
                upper = false;
            }
            _ => key.push(character),
        }
    }
    key
}

fn reject_duplicate_keys(fields: &[StoredField]) -> syn::Result<()> {
    for (index, field) in fields.iter().enumerate() {
        if fields[..index]
            .iter()
            .any(|earlier| earlier.key == field.key)
        {
            return Err(syn::Error::new_spanned(
                &field.ident,
                format!("two fields store the key \"{}\"", field.key),
            ));
        }
    }
    Ok(())
}

/// ACASER003 for an old name a declaration gives that another declaration has or that an
/// earlier declaration claims, as the managed `CheckClaims`: such a name would fill two.
fn check_claims<'a>(
    declarations: impl Iterator<Item = (&'a str, &'a Vec<LitStr>)> + Clone,
    kind: &str,
) -> syn::Result<()> {
    let mut taken: Vec<String> = declarations
        .clone()
        .map(|(own, _)| own.to_owned())
        .collect();
    for (own, former_names) in declarations {
        for name in former_names {
            let value = name.value();
            if value == own {
                continue;
            }
            if taken.contains(&value) {
                return Err(syn::Error::new_spanned(
                    name,
                    format!(
                        "ACASER003: `formerly_named` name '{value}' is already used by another {kind}"
                    ),
                ));
            }
            taken.push(value);
        }
    }
    Ok(())
}

fn members(data: &mut syn::DataEnum, owner: &str) -> syn::Result<Vec<Member>> {
    let mut members = Vec::new();
    for variant in &mut data.variants {
        if !matches!(variant.fields, Fields::Unit) {
            return Err(unstorable(
                &variant.fields,
                owner,
                "an enum stored by value holds unit variants only; mark it \
                 `#[serializable(reference)]` to hold one of several implementations",
            ));
        }
        let mut former_names = Vec::new();
        for attr in &variant.attrs {
            if attr.path().is_ident("formerly_named") {
                parse_former_names(&attr.meta, &mut former_names)?;
            }
        }
        variant
            .attrs
            .retain(|attr| !attr.path().is_ident("formerly_named"));
        members.push(Member {
            ident: variant.ident.clone(),
            former_names,
        });
    }
    let names: Vec<String> = members
        .iter()
        .map(|member| member.ident.to_string())
        .collect();
    check_claims(
        names
            .iter()
            .map(String::as_str)
            .zip(members.iter().map(|member| &member.former_names)),
        "enum member",
    )?;
    Ok(members)
}

/// The implementations of a reference contract: each variant holds one object type, whose
/// own name and former names are the ones a stored object gives.
fn implementations(data: &syn::DataEnum, owner: &str) -> syn::Result<Vec<Implementation>> {
    if data.variants.is_empty() {
        return Err(unstorable(
            &data.variants,
            owner,
            "a reference contract needs at least one implementation",
        ));
    }
    let mut implementations = Vec::new();
    for variant in &data.variants {
        let ty = match &variant.fields {
            Fields::Unnamed(fields) if fields.unnamed.len() == 1 => &fields.unnamed[0].ty,
            fields => {
                return Err(unstorable(
                    fields,
                    owner,
                    "each variant of a reference contract holds one implementation, as \
                     `Name(Type)`",
                ));
            }
        };
        if let Some(attr) = variant
            .attrs
            .iter()
            .find(|attr| attr.path().is_ident("formerly_named"))
        {
            return Err(syn::Error::new_spanned(
                attr,
                "an implementation's former names are its type's: mark the type \
                 `#[serializable(formerly_named(..))]`",
            ));
        }
        implementations.push(Implementation {
            ident: variant.ident.clone(),
            ty: ty.clone(),
        });
    }
    Ok(implementations)
}

fn unstorable_message(owner: &str, reason: &str) -> String {
    format!("ACASER005: '{owner}' cannot be stored as a value tree: {reason}")
}

/// ACASER005: the type itself cannot be stored.
fn unstorable(tokens: impl ToTokens, owner: &str, reason: &str) -> syn::Error {
    syn::Error::new_spanned(tokens, unstorable_message(owner, reason))
}

/// ACASER001: a field's type cannot be stored; `found` is the type the rule names.
fn unsupported(ty: &Type, field: &syn::Ident, owner: &str, found: String) -> syn::Error {
    syn::Error::new_spanned(
        ty,
        format!(
            "ACASER001: Field '{field}' on '{owner}' uses '{found}', which a value tree cannot \
             store: an array or list directly inside an array or list is not supported"
        ),
    )
}
