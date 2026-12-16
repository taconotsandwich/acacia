//! Resolution and member expansion for `pub type` aliases exported through
//! `pub mod script`.
//!
//! When a crate exports `pub type Joint2D = acacia_physics_core::joint::Joint<...>`,
//! `cargo-public-api` emits the alias line in the defining crate without repeating
//! the aliased type's fields, methods, or variants. This module extracts the
//! aliased `(crate, type)` target and projects its public kind, ordered public
//! fields, and members onto the `type_alias` entry so `TwinCheckAnalyzer` matches
//! the alias identically to the aliased type.

use std::collections::BTreeSet;

use super::rust_public_api::{RustApiEntry, split_path_segments};

/// Extract `(target_package, target_type_name)` from the right-hand side of a
/// `cargo-public-api` `pub type Alias = Target<...>` line.
///
/// Returns `None` for non-path targets (references, tuples, function pointers,
/// primitives, or single-segment paths).
pub fn parse_alias_target(rhs: &str) -> Option<(String, String)> {
    let trimmed = rhs.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('&')
        || trimmed.starts_with('(')
        || trimmed.starts_with('[')
        || trimmed.starts_with('*')
        || trimmed.starts_with("fn")
        || trimmed.starts_with("dyn ")
        || trimmed.starts_with("impl ")
    {
        return None;
    }

    let head = trimmed.split(['<', ' ', ';']).next().unwrap_or(trimmed).trim();
    let segs = split_path_segments(head);
    if segs.len() < 2 {
        return None;
    }

    let crate_ident = segs[0].trim();
    let type_ident = segs.last()?.trim();
    if crate_ident.is_empty() || type_ident.is_empty() {
        return None;
    }
    if !type_ident.chars().next().is_some_and(char::is_uppercase) {
        return None;
    }

    Some((crate_ident.replace('_', "-"), type_ident.to_owned()))
}

/// Extract `(target_package, target_type_name)` from an `alias_of=<pkg>::<Type>`
/// token in a `RustApiEntry`'s `detail` field.
pub fn extract_alias_target_from_detail(detail: &str) -> Option<(&str, &str)> {
    for tok in detail.split('|') {
        if let Some(rest) = tok.strip_prefix("alias_of=")
            && let Some((pkg, ty)) = rest.split_once("::")
            && !pkg.is_empty()
            && !ty.is_empty()
        {
            return Some((pkg, ty));
        }
    }
    None
}

/// Expand every `type_alias` entry in `entries` whose `detail` names a target
/// crate via `alias_of=<pkg>::<Type>` by querying `load_crate(pkg)` for the
/// aliased type's declaration and members.
pub fn expand_type_aliases_with_provider<F>(
    entries: &mut BTreeSet<RustApiEntry>,
    mut load_crate: F,
) -> Result<(), String>
where
    F: FnMut(&str) -> Result<Option<Vec<RustApiEntry>>, String>,
{
    let aliases: Vec<RustApiEntry> = entries
        .iter()
        .filter(|e| e.kind == "type_alias" && e.member_name.is_empty())
        .cloned()
        .collect();

    for alias in aliases {
        let Some((init_pkg, init_ty)) = extract_alias_target_from_detail(&alias.detail) else {
            continue;
        };

        let mut cur_pkg = init_pkg.to_owned();
        let mut cur_ty = init_ty.to_owned();
        let mut resolved: Option<(RustApiEntry, Vec<RustApiEntry>)> = None;

        for _depth in 0..4 {
            let Some(crate_entries) = load_crate(&cur_pkg)? else {
                break;
            };
            let decl = crate_entries
                .iter()
                .find(|e| e.type_name == cur_ty && e.member_name.is_empty() && e.kind != "variant_field")
                .cloned();
            let Some(decl) = decl else {
                break;
            };
            if decl.kind == "type_alias"
                && let Some((next_pkg, next_ty)) = extract_alias_target_from_detail(&decl.detail)
                && (next_pkg != cur_pkg || next_ty != cur_ty)
            {
                cur_pkg = next_pkg.to_owned();
                cur_ty = next_ty.to_owned();
                continue;
            }
            resolved = Some((decl, crate_entries));
            break;
        }

        let Some((target_decl, target_crate_entries)) = resolved else {
            continue;
        };

        let mut detail_tokens: Vec<String> = alias
            .detail
            .split('|')
            .filter(|tok| !tok.is_empty() && !tok.starts_with("alias_kind="))
            .map(str::to_owned)
            .collect();
        detail_tokens.push(format!("alias_kind={}", target_decl.kind));
        for tok in target_decl.detail.split('|') {
            if tok.starts_with("pub_fields=") && !detail_tokens.iter().any(|t| t.starts_with("pub_fields=")) {
                detail_tokens.push(tok.to_owned());
            }
        }

        entries.remove(&alias);
        let mut updated_alias = alias.clone();
        updated_alias.detail = detail_tokens.join("|");
        entries.insert(updated_alias);

        let variant_prefix = format!("{}::", target_decl.type_name);
        for member in &target_crate_entries {
            if member.type_name == target_decl.type_name && !member.member_name.is_empty() {
                let mut projected = member.clone();
                projected.crate_name = alias.crate_name.clone();
                projected.target_assembly = alias.target_assembly.clone();
                projected.type_name = alias.type_name.clone();
                projected.is_script_api = alias.is_script_api;
                entries.insert(projected);
            } else if member.kind == "variant_field"
                && let Some(variant_name) = member.type_name.strip_prefix(&variant_prefix)
            {
                let mut projected = member.clone();
                projected.crate_name = alias.crate_name.clone();
                projected.target_assembly = alias.target_assembly.clone();
                projected.type_name = format!("{}::{variant_name}", alias.type_name);
                projected.is_script_api = alias.is_script_api;
                entries.insert(projected);
            }
        }
    }

    Ok(())
}
