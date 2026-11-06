use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

use syn::{Item, ItemFn};

mod command_analysis;
mod source_location;

use self::{
    command_analysis::{ImportFacts, analyze_function},
    source_location::{FunctionLocation, function_locations, terminal_line},
};
use super::{
    FunctionFacts, FunctionId, ParsedSource, function_index, functions_with_declared_modules,
    owned_modules, parse_owned_sources, repository_modules, repository_parsed_sources,
    resolve_call, source_scope, test_inventory::DeclaredModules,
};

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct ChildStdioViolation {
    path: String,
    line: usize,
    function: String,
    terminal: &'static str,
    missing: Vec<&'static str>,
}

#[derive(Clone)]
struct LocalFunctionFacts {
    id: FunctionId,
    violations: Vec<ChildStdioViolation>,
}

#[derive(Clone, Eq, Ord, PartialEq, PartialOrd)]
struct ModuleId {
    scope: String,
    module: Vec<String>,
}

#[test]
fn repository_current_exe_children_choose_all_stdio() {
    let root = acacia_dev_support::workspace_root().expect("find workspace root");
    let violations = repository_violations(&root).expect("scan current-executable child stdio");

    assert!(
        violations.is_empty(),
        "test-reachable current-executable children driven by spawn/status must explicitly choose \
         stdin, stdout, and stderr:\n{}",
        violations
            .iter()
            .map(violation_label)
            .collect::<Vec<_>>()
            .join("\n")
    );
}

#[test]
fn current_exe_child_stdio_check_rejects_the_defect_and_accepts_controls() {
    let broken = synthetic_violations(
        r#"Command::new(std::env::current_exe().expect("current test executable"))
        .arg("fixture_child")
        .spawn()
        .unwrap();"#,
    );
    assert_eq!(broken.len(), 1);
    assert_eq!(broken[0].function, "launch_fixture");
    assert_eq!(broken[0].missing, ["stdin", "stdout", "stderr"]);
    println!(
        "child stdio teeth: broken helper rejected: {}",
        violation_label(&broken[0])
    );

    let split_binding = synthetic_violations(
        r#"let executable = std::env::current_exe()
        .unwrap()
        .canonicalize()
        .unwrap();
    let mut command = Command::new(executable);
    command.arg("fixture_child");
    command.spawn().unwrap();"#,
    );
    assert_eq!(split_binding.len(), 1);
    assert_eq!(split_binding[0].function, "launch_fixture");
    println!(
        "child stdio teeth: split binding rejected: {}",
        violation_label(&split_binding[0])
    );

    let included_helper = violations_from_sources(&[
        (
            "crates/example/src/lib.rs",
            r#"
use std::process::Command;

#[cfg(test)]
mod tests {
    use super::*;
    include!("fixture.rs");

    #[test]
    fn fixture_contract() {
        launch_fixture();
    }
}
"#,
        ),
        (
            "crates/example/src/fixture.rs",
            r#"
fn launch_fixture() {
    Command::new(std::env::current_exe().unwrap())
        .spawn()
        .unwrap();
}
"#,
        ),
    ])
    .expect("scan included helper source");
    assert_eq!(included_helper.len(), 1);
    assert_eq!(included_helper[0].function, "launch_fixture");
    println!(
        "child stdio teeth: included helper rejected: {}",
        violation_label(&included_helper[0])
    );

    let path_module = violations_from_sources(&[
        (
            "crates/example/src/lib.rs",
            r#"
#[cfg(test)]
#[path = "fixture.rs"]
mod child;

#[test]
fn fixture_contract() {
    child::launch_fixture();
}
"#,
        ),
        (
            "crates/example/src/fixture.rs",
            r#"
use std::process::Command;

pub(super) fn launch_fixture() {
    Command::new(std::env::current_exe().unwrap())
        .spawn()
        .unwrap();
}
"#,
        ),
    ])
    .expect("scan path module source");
    assert_eq!(path_module.len(), 1);
    assert_eq!(path_module[0].function, "launch_fixture");
    println!(
        "child stdio teeth: path module helper rejected: {}",
        violation_label(&path_module[0])
    );

    let explicit_streams = synthetic_violations(
        r#"Command::new(std::env::current_exe().expect("current test executable"))
        .arg("fixture_child")
        .stdin(std::process::Stdio::inherit())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();"#,
    );
    assert!(explicit_streams.is_empty());
    println!("child stdio control: explicit streams accepted: 0 violations");

    let output = synthetic_violations(
        r#"Command::new(std::env::current_exe().expect("current test executable"))
        .arg("fixture_child")
        .output()
        .unwrap();"#,
    );
    assert!(output.is_empty());
    println!("child stdio control: output accepted: 0 violations");

    let unrelated = synthetic_violations(
        r#"Command::new("fixture-binary")
        .arg("fixture_child")
        .spawn()
        .unwrap();"#,
    );
    assert!(unrelated.is_empty());
    println!("child stdio control: unrelated program accepted: 0 violations");
}

fn synthetic_violations(command: &str) -> Vec<ChildStdioViolation> {
    let source = format!(
        r#"
use std::process::Command;

#[test]
fn fixture_contract() {{
    launch_fixture();
}}

fn launch_fixture() {{
    {command}
}}
"#
    );
    violations_from_sources(&[("crates/example/src/lib.rs", source.as_str())])
        .expect("scan synthetic source")
}

fn repository_violations(root: &Path) -> Result<Vec<ChildStdioViolation>, String> {
    let sources = repository_parsed_sources(root)?;
    let source_texts = sources
        .iter()
        .map(|source| {
            std::fs::read_to_string(root.join(&source.path))
                .map_err(|error| format!("read {}: {error}", source.path.display()))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let modules = repository_modules(root)?;
    Ok(child_stdio_violations(&sources, &source_texts, &modules))
}

fn violations_from_sources(sources: &[(&str, &str)]) -> Result<Vec<ChildStdioViolation>, String> {
    let owned = sources
        .iter()
        .map(|(path, source)| (PathBuf::from(path), (*source).to_string()))
        .collect::<Vec<_>>();
    let parsed = parse_owned_sources(&owned)?;
    let source_texts = owned
        .iter()
        .map(|(_, source)| source.clone())
        .collect::<Vec<_>>();
    let modules = owned_modules(&owned)?;
    Ok(child_stdio_violations(&parsed, &source_texts, &modules))
}

fn child_stdio_violations(
    sources: &[ParsedSource],
    source_texts: &[String],
    overrides: &DeclaredModules,
) -> Vec<ChildStdioViolation> {
    let functions = functions_with_module_overrides(sources, overrides);
    let imports = module_imports(sources, overrides);
    let local_functions =
        local_functions_with_module_overrides(sources, source_texts, overrides, &imports);
    let index = function_index(&functions);
    let local_index = local_functions.into_iter().fold(
        BTreeMap::<FunctionId, Vec<ChildStdioViolation>>::new(),
        |mut index, function| {
            index
                .entry(function.id)
                .or_default()
                .extend(function.violations);
            index
        },
    );
    let mut violations = BTreeSet::new();
    for function in &functions {
        if function.test_call_site.is_some() {
            collect_reachable_violations(
                &function.id,
                &index,
                &functions,
                &local_index,
                &mut BTreeSet::new(),
                &mut violations,
            );
        }
    }
    violations.into_iter().collect()
}

fn functions_with_module_overrides(
    sources: &[ParsedSource],
    overrides: &DeclaredModules,
) -> Vec<FunctionFacts> {
    let mut functions = Vec::new();
    for source in sources {
        let source_functions =
            functions_with_declared_modules(std::slice::from_ref(source), &DeclaredModules::new());
        let (_, default_module) = source_scope(&source.path);
        for module in source_modules(&source.path, &default_module, overrides) {
            for function in &source_functions {
                let mut function = function.clone();
                function.id.module = remap_module(&function.id.module, &default_module, &module);
                functions.push(function);
            }
        }
    }
    functions
}

fn local_functions_with_module_overrides(
    sources: &[ParsedSource],
    source_texts: &[String],
    overrides: &DeclaredModules,
    imports: &BTreeMap<ModuleId, ImportFacts>,
) -> Vec<LocalFunctionFacts> {
    let mut functions = Vec::new();
    for (source, source_text) in sources.iter().zip(source_texts) {
        let (scope, default_module) = source_scope(&source.path);
        let locations = function_locations(source_text);
        for module in source_modules(&source.path, &default_module, overrides) {
            let mut location_cursor = 0;
            collect_local_functions(
                &source.path,
                &scope,
                &module,
                &source.syntax.items,
                imports,
                &locations,
                &mut location_cursor,
                &mut functions,
            );
        }
    }
    functions
}

fn module_imports(
    sources: &[ParsedSource],
    overrides: &DeclaredModules,
) -> BTreeMap<ModuleId, ImportFacts> {
    let mut imports = BTreeMap::new();
    loop {
        let mut changed = false;
        for source in sources {
            let (scope, default_module) = source_scope(&source.path);
            for module in source_modules(&source.path, &default_module, overrides) {
                changed |=
                    collect_module_imports(&scope, &module, &source.syntax.items, &mut imports);
            }
        }
        if !changed {
            return imports;
        }
    }
}

fn collect_module_imports(
    scope: &str,
    module: &[String],
    items: &[Item],
    imports: &mut BTreeMap<ModuleId, ImportFacts>,
) -> bool {
    let parent = module
        .split_last()
        .and_then(|(_, parent)| {
            imports.get(&ModuleId {
                scope: scope.to_string(),
                module: parent.to_vec(),
            })
        })
        .cloned()
        .unwrap_or_default();
    let local = ImportFacts::from_items(items, &parent);
    let id = ModuleId {
        scope: scope.to_string(),
        module: module.to_vec(),
    };
    let mut changed = match imports.entry(id) {
        std::collections::btree_map::Entry::Vacant(entry) => {
            entry.insert(local);
            true
        }
        std::collections::btree_map::Entry::Occupied(mut entry) => entry.get_mut().merge(&local),
    };
    for item in items {
        let Item::Mod(item_mod) = item else {
            continue;
        };
        let Some((_, nested_items)) = &item_mod.content else {
            continue;
        };
        let mut nested = module.to_vec();
        nested.push(item_mod.ident.to_string());
        changed |= collect_module_imports(scope, &nested, nested_items, imports);
    }
    changed
}

fn source_modules(
    path: &Path,
    default_module: &[String],
    overrides: &DeclaredModules,
) -> Vec<Vec<String>> {
    overrides
        .get(path)
        .cloned()
        .unwrap_or_else(|| vec![default_module.to_vec()])
}

fn remap_module(module: &[String], default: &[String], actual: &[String]) -> Vec<String> {
    let mut remapped = actual.to_vec();
    remapped.extend_from_slice(module.strip_prefix(default).unwrap_or(module));
    remapped
}

fn collect_reachable_violations(
    id: &FunctionId,
    index: &BTreeMap<FunctionId, usize>,
    functions: &[FunctionFacts],
    local_index: &BTreeMap<FunctionId, Vec<ChildStdioViolation>>,
    visiting: &mut BTreeSet<FunctionId>,
    violations: &mut BTreeSet<ChildStdioViolation>,
) {
    if !visiting.insert(id.clone()) {
        return;
    }
    if let Some(local) = local_index.get(id) {
        violations.extend(local.iter().cloned());
    }
    let Some(function) = index.get(id).and_then(|index| functions.get(*index)) else {
        return;
    };
    for reference in &function.references {
        if let Some(called) = resolve_call(id, reference, index) {
            collect_reachable_violations(
                &called,
                index,
                functions,
                local_index,
                visiting,
                violations,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn collect_local_functions(
    path: &Path,
    scope: &str,
    module: &[String],
    items: &[Item],
    module_imports: &BTreeMap<ModuleId, ImportFacts>,
    locations: &[FunctionLocation],
    location_cursor: &mut usize,
    output: &mut Vec<LocalFunctionFacts>,
) {
    let imports = module_imports
        .get(&ModuleId {
            scope: scope.to_string(),
            module: module.to_vec(),
        })
        .cloned()
        .unwrap_or_default();
    for item in items {
        match item {
            Item::Fn(function) => output.push(local_function_facts(
                path,
                scope,
                module,
                function,
                &imports,
                next_function_location(function, locations, location_cursor),
            )),
            Item::Mod(item_mod) => {
                let Some((_, nested_items)) = &item_mod.content else {
                    continue;
                };
                let mut nested = module.to_vec();
                nested.push(item_mod.ident.to_string());
                collect_local_functions(
                    path,
                    scope,
                    &nested,
                    nested_items,
                    module_imports,
                    locations,
                    location_cursor,
                    output,
                );
            }
            _ => {}
        }
    }
}

fn local_function_facts(
    path: &Path,
    scope: &str,
    module: &[String],
    function: &ItemFn,
    imports: &ImportFacts,
    location: Option<&FunctionLocation>,
) -> LocalFunctionFacts {
    let name = function.sig.ident.to_string();
    let violations = analyze_function(function, imports)
        .into_iter()
        .map(|pending| {
            let line = location
                .and_then(|location| terminal_line(location, &pending))
                .or_else(|| location.map(|location| location.declaration_line))
                .unwrap_or(1);
            ChildStdioViolation {
                path: path.display().to_string(),
                line,
                function: name.clone(),
                terminal: pending.terminal,
                missing: pending.missing,
            }
        })
        .collect();
    LocalFunctionFacts {
        id: FunctionId {
            scope: scope.to_string(),
            module: module.to_vec(),
            name,
        },
        violations,
    }
}

fn next_function_location<'a>(
    function: &ItemFn,
    locations: &'a [FunctionLocation],
    cursor: &mut usize,
) -> Option<&'a FunctionLocation> {
    let name = function.sig.ident.to_string();
    while let Some(location) = locations.get(*cursor) {
        *cursor += 1;
        if location.name == name {
            return Some(location);
        }
    }
    None
}

fn violation_label(violation: &ChildStdioViolation) -> String {
    format!(
        "{}:{}: function `{}` calls `.{}()` without explicit {}",
        violation.path,
        violation.line,
        violation.function,
        violation.terminal,
        violation.missing.join(", ")
    )
}
