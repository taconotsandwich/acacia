use std::{collections::BTreeSet, path::Path};

use crate::{
    EnginePackageKind, editor_build_profile_root, list_editor_build_profiles, managed_engine_package_define,
    resolve_editor_build_profile, resolve_engine_packages,
};

use super::ManagedProjectSources;

/// Verifies that every `<ItemGroup Condition="...">` in `props_text` reproduces
/// [`ManagedProjectSources::selected_files`] identically across all bundled
/// profiles and all single-package closures (catching substring define bugs
/// such as `TILEMAP3D` matching `TILEMAP`).
pub(super) fn props_condition_mismatches(
    root: &Path,
    project: &ManagedProjectSources,
    props_text: &str,
) -> Vec<String> {
    let groups = match parse_props_groups(props_text) {
        Ok(groups) => groups,
        Err(err) => return vec![format!("{}: {err}", project.props_path())],
    };
    let cases = match selection_cases(root, project) {
        Ok(cases) => cases,
        Err(err) => return vec![format!("{}: {err}", project.props_path())],
    };
    let mut mismatches = Vec::new();
    for (label, defines, expected) in cases {
        let actual = evaluate_groups(&groups, &defines);
        if actual != expected {
            let leaked = actual.difference(&expected).cloned().collect::<Vec<_>>();
            let missing = expected.difference(&actual).cloned().collect::<Vec<_>>();
            mismatches.push(format!(
                "{} under {label} does not match catalog (leaked: {:?}, missing: {:?})",
                project.props_path(),
                leaked,
                missing
            ));
        }
    }
    mismatches
}

fn defines_for_packages(packages: &BTreeSet<String>) -> String {
    let mut defines = vec!["ACACIA_ENGINE_PACKAGE_FILTERED".to_string()];
    defines.extend(packages.iter().map(|id| managed_engine_package_define(id)));
    defines.join(";")
}

fn selection_cases(
    root: &Path,
    project: &ManagedProjectSources,
) -> Result<Vec<(String, String, BTreeSet<String>)>, String> {
    let profile_root = editor_build_profile_root(root);
    let mut cases = Vec::new();
    let profiles = list_editor_build_profiles(&profile_root).map_err(|err| err.to_string())?;
    for profile in profiles {
        let resolved = resolve_editor_build_profile(&profile_root, &profile.id).map_err(|err| err.to_string())?;
        let set: BTreeSet<String> = resolved.packages.enabled().iter().cloned().collect();
        cases.push((
            format!("profile '{}'", profile.id),
            defines_for_packages(&set),
            project.selected_files(&set),
        ));
    }
    for spec in crate::catalog() {
        if spec.kind == EnginePackageKind::Required {
            continue;
        }
        let resolved = resolve_engine_packages([spec.id]).map_err(|err| err.to_string())?;
        let set: BTreeSet<String> = resolved.enabled().iter().cloned().collect();
        cases.push((
            format!("package '{}'", spec.id),
            defines_for_packages(&set),
            project.selected_files(&set),
        ));
    }
    // Check an unfiltered (`""`) defines string as well: MSBuild compiles every group.
    cases.push(("unfiltered defines".to_string(), String::new(), project.all_files()));
    Ok(cases)
}

struct ParsedItemGroup<'a> {
    condition: Option<&'a str>,
    files: Vec<&'a str>,
}

fn parse_props_groups(props_text: &str) -> Result<Vec<ParsedItemGroup<'_>>, String> {
    let mut groups = Vec::new();
    let mut current: Option<ParsedItemGroup<'_>> = None;
    for raw in props_text.lines() {
        let line = raw.trim();
        if line.starts_with("<ItemGroup") {
            let condition = if let Some(rest) = line.strip_prefix("<ItemGroup Condition=\"") {
                let end = rest
                    .find('"')
                    .ok_or_else(|| format!("unterminated Condition attribute in `{line}`"))?;
                Some(&rest[..end])
            } else {
                None
            };
            current = Some(ParsedItemGroup {
                condition,
                files: Vec::new(),
            });
        } else if line == "</ItemGroup>" {
            if let Some(group) = current.take()
                && !group.files.is_empty()
            {
                groups.push(group);
            }
        } else if let Some(group) = current.as_mut()
            && let Some(rest) = line.strip_prefix("<Compile Include=\"")
        {
            let end = rest
                .find('"')
                .ok_or_else(|| format!("unterminated Compile Include in `{line}`"))?;
            group.files.push(&rest[..end]);
        }
    }
    Ok(groups)
}

fn evaluate_groups<'a>(groups: &[ParsedItemGroup<'a>], defines: &str) -> BTreeSet<String> {
    let mut selected = BTreeSet::new();
    let defines_arg = defines_for_eval(defines);
    for group in groups {
        let active = match group.condition {
            None => true,
            Some(cond) => eval_condition(cond, &defines_arg, defines),
        };
        if active {
            selected.extend(group.files.iter().map(|file| (*file).to_string()));
        }
    }
    selected
}

fn defines_for_eval(defines: &str) -> String {
    if defines == ";" {
        String::new()
    } else {
        defines.to_string()
    }
}

fn eval_condition(cond: &str, defines: &str, raw_defines: &str) -> bool {
    let _ = defines;
    let empty_prefix = "'$(AcaciaEnginePackageDefines)' == '' Or ";
    if let Some(rest) = cond.strip_prefix(empty_prefix) {
        if raw_defines.is_empty() {
            return true;
        }
        return eval_expr(rest.trim(), raw_defines);
    }
    eval_expr(cond.trim(), raw_defines)
}

fn eval_expr(expr: &str, defines: &str) -> bool {
    let expr = strip_outer_parens(expr.trim());
    // Split on top-level " And ", then top-level " Or ".
    let and_parts = split_top_level(expr, " And ");
    if and_parts.len() > 1 {
        return and_parts.into_iter().all(|part| eval_expr(part, defines));
    }
    let or_parts = split_top_level(expr, " Or ");
    if or_parts.len() > 1 {
        return or_parts.into_iter().any(|part| eval_expr(part, defines));
    }
    eval_atom(expr, defines)
}

fn eval_atom(atom: &str, defines: &str) -> bool {
    let atom = strip_outer_parens(atom.trim());
    const DELIM_PREFIX: &str = "$([System.String]::Concat(';', '$(AcaciaEnginePackageDefines)', ';').Contains('";
    if let Some(rest) = atom.strip_prefix(DELIM_PREFIX)
        && let Some(needle) = rest.strip_suffix("'))")
    {
        return format!(";{defines};").contains(needle);
    }
    if let Some(rest) = atom.strip_prefix("$(AcaciaEnginePackageDefines.Contains('")
        && let Some(needle) = rest.strip_suffix("'))")
    {
        return defines.contains(needle);
    }
    false
}

fn strip_outer_parens(mut s: &str) -> &str {
    loop {
        if !(s.starts_with('(') && s.ends_with(')')) {
            return s;
        }
        let mut depth = 0i32;
        let mut matched = true;
        for (idx, ch) in s.char_indices() {
            match ch {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 && idx + 1 < s.len() {
                        matched = false;
                        break;
                    }
                }
                _ => {}
            }
        }
        if matched && depth == 0 {
            s = s[1..s.len() - 1].trim();
        } else {
            return s;
        }
    }
}

fn split_top_level<'a>(s: &'a str, sep: &str) -> Vec<&'a str> {
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut last = 0usize;
    let bytes = s.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'(' => depth += 1,
            b')' => depth -= 1,
            _ if depth == 0 && s[i..].starts_with(sep) => {
                parts.push(&s[last..i]);
                i += sep.len();
                last = i;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    parts.push(&s[last..]);
    parts
}
