//! Extracts `glam` type names referenced by the Rust script API and emits
//! type-only `.config/rust-public-api.tsv` entries so
//! `Acacia.Engine.Mathematics` pairs with them without enumerating `glam`
//! internals.

use std::collections::BTreeSet;

use super::{
    RustApiEntry, find_single_colon, find_top_level_paren, is_script_decl_path, is_script_module_path,
    is_trait_impl_header, last_type_ident, split_fn_signature, split_owner_and_member, split_path_segments,
    strip_fn_prefix, strip_generics, strip_leading_attrs,
};

/// Extract every `glam::...::TypeName` type name referenced by script API
/// lines in `text`.
///
/// Only lines belonging to types in `script_types`, script module paths
/// (`<crate>::script::...`), or `pub type` / `pub fn` / `pub const` /
/// `pub static` items in `pub mod script` are inspected.
pub fn collect_mentioned_glam_types(text: &str, script_types: &BTreeSet<String>) -> BTreeSet<String> {
    let mut mentioned = BTreeSet::new();
    let mut current_owner: Option<String> = None;
    let mut in_trait_impl = false;

    for raw_line in text.lines() {
        let line = strip_leading_attrs(raw_line.trim());
        if line.is_empty() || line.contains("::__private") {
            continue;
        }
        if line.starts_with("impl") || line.starts_with("unsafe impl") {
            in_trait_impl = is_trait_impl_header(line);
            current_owner = if in_trait_impl {
                impl_self_type_ident(line)
            } else {
                inherent_impl_type_ident(line)
            };
            continue;
        }
        if line.starts_with("pub mod ") {
            current_owner = None;
            in_trait_impl = false;
            continue;
        }

        let is_script_line = if let Some(rest) = line
            .strip_prefix("pub struct ")
            .or_else(|| line.strip_prefix("pub enum "))
            .or_else(|| line.strip_prefix("pub union "))
            .or_else(|| line.strip_prefix("pub trait "))
            .or_else(|| line.strip_prefix("pub unsafe trait "))
        {
            in_trait_impl = false;
            let ty = last_type_ident(rest);
            let matched = is_script_decl_path(rest) || ty.as_ref().is_some_and(|t| script_types.contains(t));
            current_owner = ty;
            matched
        } else if let Some(rest) = line.strip_prefix("pub type ") {
            let (path_part, _) = rest.split_once('=').unwrap_or((rest, ""));
            if split_owner_and_member(path_part.trim()).is_some() {
                current_owner.as_ref().is_some_and(|o| script_types.contains(o))
            } else {
                in_trait_impl = false;
                let ty = last_type_ident(path_part.trim());
                let matched =
                    is_script_module_path(path_part.trim()) || ty.as_ref().is_some_and(|t| script_types.contains(t));
                current_owner = ty;
                matched
            }
        } else if let Some(rest) = strip_fn_prefix(line) {
            let (path_part, _) = split_fn_signature(rest);
            if let Some((owner, _)) = split_owner_and_member(path_part) {
                script_types.contains(&owner)
            } else {
                is_script_module_path(path_part)
            }
        } else if let Some(rest) = line
            .strip_prefix("pub const ")
            .or_else(|| line.strip_prefix("pub static "))
        {
            let rest = rest.strip_prefix("mut ").unwrap_or(rest);
            let end = find_single_colon(rest).unwrap_or(rest.len());
            let path_part = rest[..end].trim();
            if let Some((owner, _)) = split_owner_and_member(path_part) {
                script_types.contains(&owner)
            } else {
                is_script_module_path(path_part)
            }
        } else if let Some(rest) = line.strip_prefix("pub ") {
            if in_trait_impl {
                false
            } else if let Some(colon_idx) = find_single_colon(rest) {
                let path_part = rest[..colon_idx].trim();
                let owner = field_or_variant_owner(path_part);
                owner.is_some_and(|o| script_types.contains(&o))
            } else {
                let without_disc = rest.split('=').next().unwrap_or(rest).trim();
                let path_part =
                    find_top_level_paren(without_disc).map_or(without_disc, |idx| without_disc[..idx].trim());
                split_owner_and_member(path_part).is_some_and(|(o, _)| script_types.contains(&o))
            }
        } else {
            false
        };

        if is_script_line {
            extract_glam_type_names_from_line(line, &mut mentioned);
        }
    }

    mentioned
}

fn field_or_variant_owner(path_part: &str) -> Option<String> {
    let segs = split_path_segments(path_part);
    if segs.len() >= 3 {
        let maybe_enum = strip_generics(segs[segs.len() - 3]);
        if maybe_enum.chars().next().is_some_and(char::is_uppercase) {
            return Some(maybe_enum.to_owned());
        }
    }
    split_owner_and_member(path_part).map(|(owner, _)| owner)
}

pub(in crate::naming_policy) fn inherent_impl_type_ident(line: &str) -> Option<String> {
    let after_impl = strip_impl_header_prefix(line)?;
    let head = after_impl.split(" where ").next().unwrap_or(after_impl).trim();
    last_type_ident(head)
}

pub(in crate::naming_policy) fn impl_self_type_ident(line: &str) -> Option<String> {
    let after_for = split_top_level_for(line)?;
    let head = after_for.split(" where ").next().unwrap_or(after_for).trim();
    last_type_ident(head)
}

pub(in crate::naming_policy) fn strip_impl_header_prefix(line: &str) -> Option<&str> {
    let rest = line.strip_prefix("unsafe impl").or_else(|| line.strip_prefix("impl"))?;
    let rest = rest.trim_start();
    if let Some(after_open) = rest.strip_prefix('<') {
        let mut depth = 1usize;
        for (idx, ch) in after_open.char_indices() {
            match ch {
                '<' => depth += 1,
                '>' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(after_open[idx + 1..].trim_start());
                    }
                }
                _ => {}
            }
        }
        None
    } else {
        Some(rest)
    }
}

pub(in crate::naming_policy) fn split_top_level_for(line: &str) -> Option<&str> {
    let mut depth = 0usize;
    let bytes = line.as_bytes();
    for (idx, &byte) in bytes.iter().enumerate() {
        match byte {
            b'<' | b'(' | b'[' => depth += 1,
            b'>' | b')' | b']' => depth = depth.saturating_sub(1),
            b' ' if depth == 0 && line[idx..].starts_with(" for ") => {
                return Some(line[idx + 5..].trim());
            }
            _ => {}
        }
    }
    None
}

fn extract_glam_type_names_from_line(line: &str, out: &mut BTreeSet<String>) {
    let mut rest = line;
    while let Some(pos) = rest.find("glam::") {
        let after = &rest[pos..];
        let end = after
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == ':'))
            .unwrap_or(after.len());
        let path = &after[..end];
        let segs: Vec<&str> = path.split("::").collect();
        if segs.len() >= 2
            && let Some(last) = segs.last()
            && last.chars().next().is_some_and(char::is_uppercase)
        {
            out.insert((*last).to_owned());
        }
        rest = &after[end..];
    }
}

/// Build one type-only `RustApiEntry` per mentioned `glam` type (`kind == "struct"`,
/// empty `member_name` and `detail`, `is_script_api == true`).
pub fn glam_type_entries(mentioned_types: &BTreeSet<String>) -> Vec<RustApiEntry> {
    mentioned_types
        .iter()
        .map(|type_name| RustApiEntry {
            crate_name: "glam".to_owned(),
            target_assembly: "Acacia.Engine".to_owned(),
            kind: "struct".to_owned(),
            type_name: type_name.clone(),
            member_name: String::new(),
            detail: String::new(),
            is_script_api: true,
        })
        .collect()
}
