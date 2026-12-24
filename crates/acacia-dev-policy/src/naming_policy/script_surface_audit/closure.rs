//! Rule 4 (`rust.script-closure`): every type mentioned by a script item must
//! itself be a script item or come from `std`, `core`, `alloc`, `glam`, or
//! `uuid`, with a seal trait in `<crate>::engine` used as a supertrait or a
//! bound, `Self` projections, and `bitflags::iter::*` iterator types as
//! explicit exceptions.

use std::collections::BTreeSet;

use syn::visit::{self, Visit};
use syn::{Path as SynPath, Type, WhereClause};

use super::super::Violation;
use super::super::rust_public_api::glam_types::{impl_self_type_ident, inherent_impl_type_ident};
use super::super::rust_public_api::{
    find_single_colon, find_top_level_paren, is_excluded_type, is_script_decl_path, is_script_module_path,
    is_trait_impl_header, last_ident, last_type_ident, split_fn_signature, split_owner_and_member, split_path_segments,
    strip_fn_prefix, strip_generics, strip_leading_attrs,
};
use super::{CrateScriptApi, RULE_CLOSURE, impl_trait_path_head, is_type_like_ident};

const ALLOWED_EXTERNAL_CRATES: &[&str] = &["std", "core", "alloc", "glam", "uuid"];

/// Rule 4: check that every type mentioned in a script item's signatures,
/// public fields, `Deref` targets, trait bounds, and associated types is
/// itself a script item or comes from `std`, `core`, `alloc`, `glam`, or
/// `uuid`. The sole exception is a seal trait in `<crate>::engine` named as a
/// bound: a supertrait, a generic or `impl` bound, a where-clause bound, or an
/// associated type bound. Games can name neither the seal nor `engine`.
pub fn check_closure(crates: &[CrateScriptApi<'_>]) -> Vec<Violation> {
    let mut known_script_types: BTreeSet<(String, String)> = BTreeSet::new();
    for krate in crates {
        let crate_ident = krate.package.replace('-', "_");
        for name in krate.exported_names {
            if is_type_like_ident(name) {
                known_script_types.insert((crate_ident.clone(), name.clone()));
            }
        }
        for (name, source_pkg) in krate.foreign_sources {
            if is_type_like_ident(name) {
                known_script_types.insert((source_pkg.replace('-', "_"), name.clone()));
            }
        }
        for raw_line in krate.public_api_text.lines() {
            let line = strip_leading_attrs(raw_line.trim());
            if let Some(rest) = line.strip_prefix("pub use ") {
                let path = rest.split(';').next().unwrap_or(rest).trim();
                if is_script_module_path(path)
                    && let Some(ident) = last_ident(path)
                    && is_type_like_ident(&ident)
                {
                    known_script_types.insert((crate_ident.clone(), ident));
                }
            }
        }
    }

    let mut violations = Vec::new();
    for krate in crates {
        let crate_ident = krate.package.replace('-', "_");
        let mut seen = BTreeSet::new();
        let mut in_trait_impl = false;
        let mut current_impl_is_script_relevant = false;
        let mut in_trait_def = false;

        for raw_line in krate.public_api_text.lines() {
            let line = strip_leading_attrs(raw_line.trim());
            if line.is_empty() || line.contains("::__private") {
                continue;
            }

            if line.starts_with("impl") || line.starts_with("unsafe impl") {
                in_trait_def = false;
                in_trait_impl = is_trait_impl_header(line);
                if in_trait_impl {
                    let self_ty = impl_self_type_ident(line);
                    let owner_is_script = self_ty
                        .as_ref()
                        .is_some_and(|t| krate.exported_names.contains(t) && !is_excluded_type(t));
                    let trait_part = impl_trait_path_head(line).unwrap_or("");
                    let is_deref = is_deref_trait_path(trait_part);
                    let is_script_trait = is_allowed_type_path(trait_part, &crate_ident, &known_script_types, false);
                    current_impl_is_script_relevant = owner_is_script && (is_deref || is_script_trait);
                    let impl_subject = self_ty.as_deref().unwrap_or("");
                    if current_impl_is_script_relevant && let Some(generics) = impl_header_generics(line) {
                        check_generic_param_bounds(
                            generics,
                            krate.package,
                            &crate_ident,
                            impl_subject,
                            &known_script_types,
                            &mut seen,
                            &mut violations,
                        );
                    }
                    if current_impl_is_script_relevant && let Some(where_clause) = split_where_clause(line) {
                        check_fragment_types(
                            where_clause,
                            FragmentKind::WhereClause,
                            krate.package,
                            &crate_ident,
                            impl_subject,
                            "where clause",
                            true,
                            &known_script_types,
                            &mut seen,
                            &mut violations,
                        );
                    }
                } else {
                    let self_ty = inherent_impl_type_ident(line);
                    current_impl_is_script_relevant = self_ty
                        .as_ref()
                        .is_some_and(|t| krate.exported_names.contains(t) && !is_excluded_type(t));
                }
                continue;
            }

            if line.starts_with("pub mod ") {
                in_trait_impl = false;
                in_trait_def = false;
                current_impl_is_script_relevant = false;
                continue;
            }

            if let Some(rest) = line
                .strip_prefix("pub trait ")
                .or_else(|| line.strip_prefix("pub unsafe trait "))
            {
                in_trait_impl = false;
                in_trait_def = true;
                let trait_name = last_type_ident(rest).unwrap_or_default();
                let is_script = (is_script_decl_path(rest) || krate.exported_names.contains(&trait_name))
                    && !is_excluded_type(&trait_name);
                current_impl_is_script_relevant = is_script;
                if is_script {
                    if let Some(colon_idx) = find_single_colon(rest) {
                        let tail = rest[colon_idx + 1..].trim();
                        let (bounds, where_opt) = split_tail_where(tail);
                        check_fragment_types(
                            bounds,
                            FragmentKind::Bounds,
                            krate.package,
                            &crate_ident,
                            &trait_name,
                            "supertrait bound",
                            true,
                            &known_script_types,
                            &mut seen,
                            &mut violations,
                        );
                        if let Some(where_clause) = where_opt {
                            check_fragment_types(
                                where_clause,
                                FragmentKind::WhereClause,
                                krate.package,
                                &crate_ident,
                                &trait_name,
                                "where clause",
                                true,
                                &known_script_types,
                                &mut seen,
                                &mut violations,
                            );
                        }
                    } else if let Some(where_clause) = split_where_clause(rest) {
                        check_fragment_types(
                            where_clause,
                            FragmentKind::WhereClause,
                            krate.package,
                            &crate_ident,
                            &trait_name,
                            "where clause",
                            true,
                            &known_script_types,
                            &mut seen,
                            &mut violations,
                        );
                    }
                }
                continue;
            }

            if let Some(rest) = line
                .strip_prefix("pub struct ")
                .or_else(|| line.strip_prefix("pub enum "))
                .or_else(|| line.strip_prefix("pub union "))
            {
                in_trait_impl = false;
                in_trait_def = false;
                let type_name = last_type_ident(rest).unwrap_or_default();
                let is_script = (is_script_decl_path(rest) || krate.exported_names.contains(&type_name))
                    && !is_excluded_type(&type_name);
                current_impl_is_script_relevant = is_script;
                if is_script && let Some(where_clause) = split_where_clause(rest) {
                    check_fragment_types(
                        where_clause,
                        FragmentKind::WhereClause,
                        krate.package,
                        &crate_ident,
                        &type_name,
                        "where clause",
                        true,
                        &known_script_types,
                        &mut seen,
                        &mut violations,
                    );
                }
                continue;
            }

            if let Some(rest) = line.strip_prefix("pub type ") {
                let (lhs, rhs_opt) = match rest.split_once('=') {
                    Some((l, r)) => (l.trim(), Some(r.trim())),
                    None => (rest.trim(), None),
                };
                if let Some((owner, assoc)) = split_owner_and_member(lhs) {
                    if current_impl_is_script_relevant && !is_excluded_type(&owner) {
                        let subject = format!("{owner}::{assoc}");
                        if let Some(colon_idx) = find_single_colon(lhs) {
                            let bounds = lhs[colon_idx + 1..].trim();
                            check_fragment_types(
                                bounds,
                                FragmentKind::Bounds,
                                krate.package,
                                &crate_ident,
                                &subject,
                                "associated type bound",
                                true,
                                &known_script_types,
                                &mut seen,
                                &mut violations,
                            );
                        }
                        if let Some(rhs) = rhs_opt {
                            let ty_str = rhs.split(" where ").next().unwrap_or(rhs).trim();
                            check_fragment_types(
                                ty_str,
                                FragmentKind::Type,
                                krate.package,
                                &crate_ident,
                                &subject,
                                "associated type",
                                false,
                                &known_script_types,
                                &mut seen,
                                &mut violations,
                            );
                        }
                    }
                } else {
                    in_trait_impl = false;
                    in_trait_def = false;
                    let alias_name = last_type_ident(lhs).unwrap_or_default();
                    let is_script = (is_script_module_path(lhs) || krate.exported_names.contains(&alias_name))
                        && !is_excluded_type(&alias_name);
                    current_impl_is_script_relevant = is_script;
                    if is_script && let Some(rhs) = rhs_opt {
                        // Check generic arguments of a type alias rather than its
                        // defining template path (e.g. `Joint<Vec2, JointKind2D>`).
                        if let Some(args) = extract_top_level_generics(rhs) {
                            check_fragment_types(
                                args,
                                FragmentKind::TypeList,
                                krate.package,
                                &crate_ident,
                                &alias_name,
                                "type alias argument",
                                false,
                                &known_script_types,
                                &mut seen,
                                &mut violations,
                            );
                        }
                    }
                }
                continue;
            }

            if let Some(rest) = strip_fn_prefix(line) {
                let (path_part, params_and_ret) = split_fn_signature(rest);
                let (owner_subject, should_check) = if let Some((owner, method)) = split_owner_and_member(path_part) {
                    let ok = if in_trait_impl {
                        current_impl_is_script_relevant
                    } else if in_trait_def {
                        krate.exported_names.contains(&owner) || current_impl_is_script_relevant
                    } else {
                        krate.exported_names.contains(&owner)
                    };
                    (format!("{owner}::{method}"), ok && !is_excluded_type(&owner))
                } else {
                    let fn_name = last_ident(path_part).unwrap_or_default();
                    let ok = is_script_module_path(path_part);
                    (fn_name, ok)
                };
                if should_check {
                    check_fn_signature_types(
                        path_part,
                        params_and_ret,
                        krate.package,
                        &crate_ident,
                        &owner_subject,
                        &known_script_types,
                        &mut seen,
                        &mut violations,
                    );
                }
                continue;
            }

            if let Some(rest) = line
                .strip_prefix("pub const ")
                .or_else(|| line.strip_prefix("pub static "))
            {
                let rest = rest.strip_prefix("mut ").unwrap_or(rest);
                if let Some(colon_idx) = find_single_colon(rest) {
                    let path_part = rest[..colon_idx].trim();
                    let ty_str = rest[colon_idx + 1..].trim();
                    let (subject, should_check) = if let Some((owner, item)) = split_owner_and_member(path_part) {
                        let ok = (!in_trait_impl || current_impl_is_script_relevant)
                            && krate.exported_names.contains(&owner)
                            && !is_excluded_type(&owner);
                        (format!("{owner}::{item}"), ok)
                    } else {
                        (
                            last_ident(path_part).unwrap_or_default(),
                            is_script_module_path(path_part),
                        )
                    };
                    if should_check {
                        check_fragment_types(
                            ty_str,
                            FragmentKind::Type,
                            krate.package,
                            &crate_ident,
                            &subject,
                            "const/static type",
                            false,
                            &known_script_types,
                            &mut seen,
                            &mut violations,
                        );
                    }
                }
                continue;
            }

            if let Some(rest) = line.strip_prefix("pub ") {
                if in_trait_impl {
                    continue;
                }
                if let Some(colon_idx) = find_single_colon(rest) {
                    let path_part = rest[..colon_idx].trim();
                    let ty_str = rest[colon_idx + 1..].trim();
                    let segs = split_path_segments(path_part);
                    let owner = field_owner_from_segments(&segs);
                    if let Some((owner_name, subject)) = owner
                        && krate.exported_names.contains(&owner_name)
                        && !is_excluded_type(&owner_name)
                    {
                        check_fragment_types(
                            ty_str,
                            FragmentKind::Type,
                            krate.package,
                            &crate_ident,
                            &subject,
                            "public field type",
                            false,
                            &known_script_types,
                            &mut seen,
                            &mut violations,
                        );
                    }
                } else {
                    let without_disc = rest.split('=').next().unwrap_or(rest).trim();
                    if let Some(open) = find_top_level_paren(without_disc)
                        && let Some(close) = find_matching_paren(&without_disc[open..])
                    {
                        let path_part = without_disc[..open].trim();
                        let inner = &without_disc[open + 1..open + close];
                        if let Some((owner, variant)) = split_owner_and_member(path_part)
                            && krate.exported_names.contains(&owner)
                            && !is_excluded_type(&owner)
                        {
                            check_fragment_types(
                                inner,
                                FragmentKind::TypeList,
                                krate.package,
                                &crate_ident,
                                &format!("{owner}::{variant}"),
                                "enum variant field",
                                false,
                                &known_script_types,
                                &mut seen,
                                &mut violations,
                            );
                        }
                    }
                }
            }
        }
    }

    violations
}

#[derive(Clone, Copy)]
enum FragmentKind {
    Type,
    TypeList,
    Bounds,
    WhereClause,
}

#[expect(clippy::too_many_arguments)]
fn check_fragment_types(
    fragment: &str,
    kind: FragmentKind,
    package: &str,
    crate_ident: &str,
    subject: &str,
    context_label: &str,
    allow_seal_bound: bool,
    known_script_types: &BTreeSet<(String, String)>,
    seen: &mut BTreeSet<(String, String, String)>,
    violations: &mut Vec<Violation>,
) {
    let trimmed = fragment.trim();
    if trimmed.is_empty() {
        return;
    }
    let mut paths = Vec::new();
    match kind {
        FragmentKind::Type => {
            if let Ok(ty) = syn::parse_str::<Type>(trimmed) {
                let mut collector = TypePathCollector { paths: &mut paths };
                collector.visit_type(&ty);
            } else {
                collect_fallback_paths(trimmed, &mut paths);
            }
        }
        FragmentKind::TypeList => {
            for item in split_top_level_commas(trimmed) {
                let item = item.trim();
                if item.is_empty() {
                    continue;
                }
                if let Ok(ty) = syn::parse_str::<Type>(item) {
                    let mut collector = TypePathCollector { paths: &mut paths };
                    collector.visit_type(&ty);
                } else {
                    collect_fallback_paths(item, &mut paths);
                }
            }
        }
        FragmentKind::Bounds => {
            let synthetic = format!("__T: {trimmed}");
            if let Ok(param) = syn::parse_str::<syn::TypeParam>(&synthetic) {
                let mut collector = TypePathCollector { paths: &mut paths };
                collector.visit_type_param(&param);
            } else {
                collect_fallback_paths(trimmed, &mut paths);
            }
        }
        FragmentKind::WhereClause => {
            let synthetic = if trimmed.starts_with("where ") {
                trimmed.to_owned()
            } else {
                format!("where {trimmed}")
            };
            if let Ok(clause) = syn::parse_str::<WhereClause>(&synthetic) {
                let mut collector = TypePathCollector { paths: &mut paths };
                collector.visit_where_clause(&clause);
            } else {
                collect_fallback_paths(trimmed, &mut paths);
            }
        }
    }

    for MentionedPath { path, as_bound } in paths {
        if !is_allowed_type_path(&path, crate_ident, known_script_types, allow_seal_bound && as_bound)
            && seen.insert((package.to_owned(), subject.to_owned(), path.clone()))
        {
            violations.push(Violation {
                rule: RULE_CLOSURE,
                location: package.to_owned(),
                subject: subject.to_owned(),
                message: format!("{context_label} mentions non-script type `{path}` outside std/core/alloc/glam/uuid"),
            });
        }
    }
}

#[expect(clippy::too_many_arguments)]
fn check_fn_signature_types(
    path_part: &str,
    params_and_ret: &str,
    package: &str,
    crate_ident: &str,
    subject: &str,
    known_script_types: &BTreeSet<(String, String)>,
    seen: &mut BTreeSet<(String, String, String)>,
    violations: &mut Vec<Violation>,
) {
    if let Some(generics) = extract_top_level_generics(path_part) {
        check_generic_param_bounds(
            generics,
            package,
            crate_ident,
            subject,
            known_script_types,
            seen,
            violations,
        );
    }

    if let Some(close) = find_matching_paren_from_inner(params_and_ret) {
        let params = &params_and_ret[..close];
        let tail = params_and_ret[close + 1..].trim();
        for param in split_top_level_commas(params) {
            let param = param.trim();
            if param.is_empty() || is_plain_self_param(param) {
                continue;
            }
            let ty_str = param.strip_prefix("self:").map_or(param, str::trim);
            check_fragment_types(
                ty_str,
                FragmentKind::Type,
                package,
                crate_ident,
                subject,
                "parameter type",
                false,
                known_script_types,
                seen,
                violations,
            );
        }

        let (ret_opt, where_opt) = if let Some(after_arrow) = tail.strip_prefix("->") {
            let (ret, where_part) = split_tail_where(after_arrow.trim());
            (Some(ret), where_part)
        } else {
            (
                None,
                tail.strip_prefix("where ")
                    .map(str::trim)
                    .or_else(|| split_where_clause(tail)),
            )
        };
        if let Some(ret) = ret_opt {
            check_fragment_types(
                ret,
                FragmentKind::Type,
                package,
                crate_ident,
                subject,
                "return type",
                false,
                known_script_types,
                seen,
                violations,
            );
        }
        if let Some(where_clause) = where_opt {
            check_fragment_types(
                where_clause,
                FragmentKind::WhereClause,
                package,
                crate_ident,
                subject,
                "where clause",
                true,
                known_script_types,
                seen,
                violations,
            );
        }
    }
}

fn check_generic_param_bounds(
    generics: &str,
    package: &str,
    crate_ident: &str,
    subject: &str,
    known_script_types: &BTreeSet<(String, String)>,
    seen: &mut BTreeSet<(String, String, String)>,
    violations: &mut Vec<Violation>,
) {
    for param in split_top_level_commas(generics) {
        if let Some(colon_idx) = find_single_colon(param) {
            let bounds = param[colon_idx + 1..].trim();
            if !bounds.is_empty() {
                check_fragment_types(
                    bounds,
                    FragmentKind::Bounds,
                    package,
                    crate_ident,
                    subject,
                    "generic bound",
                    true,
                    known_script_types,
                    seen,
                    violations,
                );
            }
        }
    }
}

/// A path a fragment names, and whether it names the trait of a bound rather
/// than a type: only a bound may name a same-crate seal.
struct MentionedPath {
    path: String,
    as_bound: bool,
}

struct TypePathCollector<'a> {
    paths: &'a mut Vec<MentionedPath>,
}

impl TypePathCollector<'_> {
    fn push_syn_path(&mut self, path: &SynPath, as_bound: bool) {
        if path.segments.len() < 2 {
            return;
        }
        let segs: Vec<String> = path.segments.iter().map(|s| s.ident.to_string()).collect();
        if let Some(last) = segs.last()
            && is_type_like_ident(last)
        {
            self.paths.push(MentionedPath {
                path: segs.join("::"),
                as_bound,
            });
        }
    }
}

impl<'ast> Visit<'ast> for TypePathCollector<'_> {
    fn visit_type_path(&mut self, node: &'ast syn::TypePath) {
        if node.qself.is_none() {
            self.push_syn_path(&node.path, false);
        }
        visit::visit_type_path(self, node);
    }

    fn visit_trait_bound(&mut self, node: &'ast syn::TraitBound) {
        self.push_syn_path(&node.path, true);
        visit::visit_trait_bound(self, node);
    }
}

fn collect_fallback_paths(text: &str, out: &mut Vec<MentionedPath>) {
    let bytes = text.as_bytes();
    let mut idx = 0usize;
    while idx < bytes.len() {
        if bytes[idx].is_ascii_alphabetic() || bytes[idx] == b'_' {
            let start = idx;
            while idx < bytes.len()
                && (bytes[idx].is_ascii_alphanumeric()
                    || bytes[idx] == b'_'
                    || (bytes[idx] == b':' && idx + 1 < bytes.len() && bytes[idx + 1] == b':'))
            {
                if bytes[idx] == b':' {
                    idx += 2;
                } else {
                    idx += 1;
                }
            }
            let token = &text[start..idx];
            if token.contains("::") {
                let segs: Vec<&str> = token.split("::").collect();
                if let Some(last) = segs.last()
                    && is_type_like_ident(last)
                {
                    out.push(MentionedPath {
                        path: token.to_owned(),
                        as_bound: false,
                    });
                }
            }
        } else {
            idx += 1;
        }
    }
}

fn is_allowed_type_path(
    path: &str,
    current_crate_ident: &str,
    known_script_types: &BTreeSet<(String, String)>,
    allow_seal: bool,
) -> bool {
    let head = path.split('<').next().unwrap_or(path).trim();
    let segs = split_path_segments(head);
    if segs.len() < 2 {
        return true;
    }
    let root = strip_generics(segs[0]);
    if root == "Self" || ALLOWED_EXTERNAL_CRATES.contains(&root) {
        return true;
    }
    if root == "bitflags" && segs.len() >= 3 && strip_generics(segs[1]) == "iter" {
        return true;
    }
    if allow_seal && segs.len() >= 3 && root == current_crate_ident && strip_generics(segs[1]) == "engine" {
        return true;
    }
    // Check an associated-type projection like `crate::mod::Type::Assoc` via `Type`.
    let target = strip_generics(segs[segs.len() - 1]);
    if known_script_types.contains(&(root.to_owned(), target.to_owned())) {
        return true;
    }
    if segs.len() >= 3 {
        let prev = strip_generics(segs[segs.len() - 2]);
        if is_type_like_ident(prev) && known_script_types.contains(&(root.to_owned(), prev.to_owned())) {
            return true;
        }
    }
    false
}

fn is_deref_trait_path(trait_path: &str) -> bool {
    let head = trait_path.split('<').next().unwrap_or(trait_path).trim();
    matches!(
        head,
        "core::ops::deref::Deref"
            | "core::ops::Deref"
            | "std::ops::Deref"
            | "core::ops::deref::DerefMut"
            | "core::ops::DerefMut"
            | "std::ops::DerefMut"
    )
}

fn is_plain_self_param(param: &str) -> bool {
    let p = param.trim();
    let p = match p.strip_prefix("&'") {
        Some(rest) => rest.split_once(' ').map_or("", |(_, tail)| tail).trim(),
        None => p.strip_prefix('&').map_or(p, str::trim),
    };
    let p = p.strip_prefix("mut ").map_or(p, str::trim);
    p == "self"
}

fn field_owner_from_segments(segs: &[&str]) -> Option<(String, String)> {
    if segs.len() >= 3 {
        let maybe_enum = strip_generics(segs[segs.len() - 3]);
        if is_type_like_ident(maybe_enum) {
            let variant = strip_generics(segs[segs.len() - 2]);
            let field = strip_generics(segs[segs.len() - 1]);
            return Some((maybe_enum.to_owned(), format!("{maybe_enum}::{variant}::{field}")));
        }
    }
    if segs.len() >= 2 {
        let owner = strip_generics(segs[segs.len() - 2]);
        let field = strip_generics(segs[segs.len() - 1]);
        if is_type_like_ident(owner) {
            return Some((owner.to_owned(), format!("{owner}::{field}")));
        }
    }
    None
}

/// The generic parameters an `impl<...>` header declares, without the angle
/// brackets: `None` when the header declares none.
fn impl_header_generics(line: &str) -> Option<&str> {
    let rest = line.strip_prefix("unsafe impl").or_else(|| line.strip_prefix("impl"))?;
    if !rest.starts_with('<') {
        return None;
    }
    extract_top_level_generics(rest)
}

fn split_where_clause(text: &str) -> Option<&str> {
    text.find(" where ").map(|idx| text[idx + 7..].trim())
}

fn split_tail_where(text: &str) -> (&str, Option<&str>) {
    match text.find(" where ") {
        Some(idx) => (text[..idx].trim(), Some(text[idx + 7..].trim())),
        None => (text.trim(), None),
    }
}

fn extract_top_level_generics(text: &str) -> Option<&str> {
    let open = text.find('<')?;
    let rest = &text[open + 1..];
    let mut depth = 1usize;
    for (idx, ch) in rest.char_indices() {
        match ch {
            '<' => depth += 1,
            '>' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&rest[..idx]);
                }
            }
            _ => {}
        }
    }
    None
}

fn find_matching_paren(text_starting_with_open: &str) -> Option<usize> {
    let mut depth = 0usize;
    for (idx, ch) in text_starting_with_open.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(idx);
                }
            }
            _ => {}
        }
    }
    None
}

fn find_matching_paren_from_inner(inner: &str) -> Option<usize> {
    let mut depth = 1usize;
    for (idx, ch) in inner.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(idx);
                }
            }
            _ => {}
        }
    }
    None
}

fn split_top_level_commas(text: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut angle = 0usize;
    let mut paren = 0usize;
    let mut bracket = 0usize;
    let mut start = 0usize;
    for (idx, ch) in text.char_indices() {
        match ch {
            '<' => angle += 1,
            '>' => angle = angle.saturating_sub(1),
            '(' => paren += 1,
            ')' => paren = paren.saturating_sub(1),
            '[' => bracket += 1,
            ']' => bracket = bracket.saturating_sub(1),
            ',' if angle == 0 && paren == 0 && bracket == 0 => {
                parts.push(text[start..idx].trim());
                start = idx + 1;
            }
            _ => {}
        }
    }
    if start <= text.len() {
        parts.push(text[start..].trim());
    }
    parts
}
