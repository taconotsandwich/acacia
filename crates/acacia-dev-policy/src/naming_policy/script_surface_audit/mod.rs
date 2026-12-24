//! Opt-in audit checks for the Rust script API surface (`pub mod script`).
//!
//! Covers three rules:
//! - Closure (`rust.script-closure`, in `closure`): every type mentioned by a
//!   script item must itself be a script item or come from `std`, `core`,
//!   `alloc`, `glam`, or `uuid`, with a seal trait in `<crate>::engine`,
//!   as a supertrait or as a bound, as the sole exception.
//! - World type privacy (`rust.script-world-pub-fields`): every `Component` or
//!   `Resource` exported by `pub mod script` has zero `pub` fields.
//! - Hidden items (`rust.script-doc-hidden`, in `doc_hidden`): no
//!   `#[doc(hidden)]` on a script-exported item outside `pub mod __private`.

pub mod closure;
pub mod doc_hidden;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use super::rust_public_api::glam_types::{split_top_level_for, strip_impl_header_prefix};
use super::rust_public_api::{
    self, find_single_colon, is_excluded_type, is_trait_impl_header, last_type_ident, split_owner_and_member,
    split_path_segments, strip_fn_prefix, strip_generics, strip_leading_attrs,
};
use super::script_crates::{derive_crate_features, features_for_crate};
use super::script_module;
use super::{RuleReport, Violation};

pub const RULE_CLOSURE: &str = "rust.script-closure";
pub const RULE_WORLD_PUB_FIELDS: &str = "rust.script-world-pub-fields";
pub const RULE_DOC_HIDDEN: &str = "rust.script-doc-hidden";

/// Per-crate inputs for the `cargo-public-api`-backed audit checks.
pub struct CrateScriptApi<'a> {
    pub package: &'a str,
    pub exported_names: &'a BTreeSet<String>,
    pub foreign_sources: &'a BTreeMap<String, String>,
    pub public_api_text: &'a str,
}

/// Run all three script-surface audit checks across every workspace crate with
/// `pub mod script`.
pub fn run_workspace_audit(root: &Path) -> Result<Vec<RuleReport>, String> {
    let pins = rust_public_api::read_pins(root)?;
    rust_public_api::verify_tool_pin(&pins)?;
    let derived_features = derive_crate_features(root)?;
    let script_crates = script_module::discover_script_crates(root)?;
    let target_dir = root.join("target/acacia-dev/public-api");

    let mut raw_outputs = Vec::with_capacity(script_crates.len());
    let total = script_crates.len();
    for (idx, info) in script_crates.iter().enumerate() {
        eprintln!("script-surface-audit: [{}/{}] {}", idx + 1, total, info.package);
        let features = features_for_crate(&derived_features, &info.package);
        let raw =
            rust_public_api::run_cargo_public_api(root, &target_dir, &pins.miri_toolchain, &info.package, &features)?;
        raw_outputs.push(raw);
    }

    let api_inputs: Vec<CrateScriptApi<'_>> = script_crates
        .iter()
        .zip(raw_outputs.iter())
        .map(|(info, raw)| CrateScriptApi {
            package: &info.package,
            exported_names: &info.exported_names,
            foreign_sources: &info.foreign_sources,
            public_api_text: raw,
        })
        .collect();

    let closure_violations = closure::check_closure(&api_inputs);
    let world_field_violations = check_world_pub_fields(&api_inputs);
    let doc_hidden_violations = doc_hidden::check_doc_hidden_workspace(root, &script_crates)?;

    Ok(vec![
        RuleReport::new(RULE_CLOSURE, closure_violations),
        RuleReport::new(RULE_WORLD_PUB_FIELDS, world_field_violations),
        RuleReport::new(RULE_DOC_HIDDEN, doc_hidden_violations),
    ])
}

/// Rule 2: check that every `Component` or `Resource` exported by
/// `pub mod script` has zero `pub` fields.
pub fn check_world_pub_fields(crates: &[CrateScriptApi<'_>]) -> Vec<Violation> {
    let mut world_types: BTreeMap<(String, String), &'static str> = BTreeMap::new();
    let mut alias_targets: Vec<(String, String, String, String)> = Vec::new();

    for krate in crates {
        let crate_ident = krate.package.replace('-', "_");
        for raw_line in krate.public_api_text.lines() {
            let line = strip_leading_attrs(raw_line.trim());
            if line.starts_with("impl") || line.starts_with("unsafe impl") {
                if let Some(trait_path) = impl_trait_path_head(line)
                    && let Some(world_kind) = classify_world_trait(trait_path)
                    && let Some(after_for) = split_top_level_for(line)
                {
                    let target_head = after_for.split(" where ").next().unwrap_or(after_for).trim();
                    let segs = split_path_segments(target_head);
                    if let Some(type_name) = last_type_ident(target_head) {
                        let target_crate = if segs.len() >= 2 {
                            strip_generics(segs[0]).to_owned()
                        } else {
                            crate_ident.clone()
                        };
                        world_types.insert((target_crate, type_name), world_kind);
                    }
                }
            } else if let Some(rest) = line.strip_prefix("pub type ")
                && let Some((lhs, rhs)) = rest.split_once('=')
                && split_owner_and_member(lhs.trim()).is_none()
                && let Some(alias_name) = last_type_ident(lhs.trim())
            {
                let rhs_head = rhs.trim().split(['<', ' ', ';']).next().unwrap_or("").trim();
                let segs = split_path_segments(rhs_head);
                if segs.len() >= 2
                    && let Some(target_name) = segs.last()
                    && is_type_like_ident(target_name)
                {
                    alias_targets.push((
                        crate_ident.clone(),
                        alias_name,
                        segs[0].to_owned(),
                        (*target_name).to_owned(),
                    ));
                }
            }
        }
    }

    for (alias_crate, alias_name, target_crate, target_name) in alias_targets {
        if let Some(&kind) = world_types.get(&(target_crate, target_name)) {
            world_types.insert((alias_crate, alias_name), kind);
        }
    }

    let mut violations = Vec::new();
    let mut seen = BTreeSet::new();
    for krate in crates {
        let crate_ident = krate.package.replace('-', "_");
        let mut in_trait_impl = false;
        for raw_line in krate.public_api_text.lines() {
            let line = strip_leading_attrs(raw_line.trim());
            if line.is_empty() || line.contains("::__private") {
                continue;
            }
            if line.starts_with("impl") || line.starts_with("unsafe impl") {
                in_trait_impl = is_trait_impl_header(line);
                continue;
            }
            if line.starts_with("pub struct ")
                || line.starts_with("pub enum ")
                || line.starts_with("pub trait ")
                || line.starts_with("pub unsafe trait ")
                || line.starts_with("pub union ")
                || line.starts_with("pub mod ")
            {
                in_trait_impl = false;
                continue;
            }
            if let Some(rest) = line.strip_prefix("pub type ") {
                let (lhs, _) = rest.split_once('=').unwrap_or((rest, ""));
                if split_owner_and_member(lhs.trim()).is_none() {
                    in_trait_impl = false;
                }
                continue;
            }
            if in_trait_impl
                || line.starts_with("pub const ")
                || line.starts_with("pub static ")
                || strip_fn_prefix(line).is_some()
                || line.starts_with("pub use ")
                || line.starts_with("pub macro ")
            {
                continue;
            }
            if let Some(rest) = line.strip_prefix("pub ")
                && let Some(colon_idx) = find_single_colon(rest)
            {
                let path_part = rest[..colon_idx].trim();
                let segs = split_path_segments(path_part);
                // Skip enum variant fields (Enum::Variant::field).
                if segs.len() >= 3
                    && strip_generics(segs[segs.len() - 3])
                        .chars()
                        .next()
                        .is_some_and(char::is_uppercase)
                {
                    continue;
                }
                if let Some((owner, field)) = split_owner_and_member(path_part)
                    && krate.exported_names.contains(&owner)
                    && !is_excluded_type(&owner)
                    && let Some(&world_kind) = world_types.get(&(crate_ident.clone(), owner.clone()))
                    && seen.insert((krate.package.to_owned(), owner.clone(), field.clone()))
                {
                    violations.push(Violation {
                        rule: RULE_WORLD_PUB_FIELDS,
                        location: krate.package.to_owned(),
                        subject: format!("{owner}::{field}"),
                        message: format!(
                            "script-exported {world_kind} `{owner}` must have zero `pub` fields; \
                             make `{field}` private and expose accessors"
                        ),
                    });
                }
            }
        }
    }

    violations
}

fn classify_world_trait(trait_path: &str) -> Option<&'static str> {
    let head = trait_path.split('<').next().unwrap_or(trait_path).trim();
    let segs = split_path_segments(head);
    match segs.as_slice() {
        ["acacia_ecs", "component", "Component"] | ["acacia_ecs", "Component"] | ["Component"] => Some("Component"),
        ["acacia_core", "asset_id", "Resource"] | ["acacia_core", "Resource"] | ["Resource"] => Some("Resource"),
        _ => None,
    }
}

pub(super) fn is_type_like_ident(name: &str) -> bool {
    name.chars().next().is_some_and(char::is_uppercase)
}

pub(super) fn impl_trait_path_head(line: &str) -> Option<&str> {
    let after_impl = strip_impl_header_prefix(line)?;
    let mut depth = 0usize;
    let bytes = after_impl.as_bytes();
    for (idx, &byte) in bytes.iter().enumerate() {
        match byte {
            b'<' | b'(' | b'[' => depth += 1,
            b'>' | b')' | b']' => depth = depth.saturating_sub(1),
            b' ' if depth == 0 && after_impl[idx..].starts_with(" for ") => {
                return Some(after_impl[..idx].trim());
            }
            _ => {}
        }
    }
    None
}
