use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use super::managed_imports::{ManagedImport, collect_csharp_paths};
use super::supplemental_retention::{domain_table_exports, parse_supplemental_retention};

struct ExcludedManagedImport {
    path: &'static str,
    library: &'static str,
    symbol: &'static str,
}

const NON_RUNTIME_IMPORTS: &[ExcludedManagedImport] = &[
    ExcludedManagedImport {
        path: "dotnet/Acacia/Editor/NativeEditorHost.cs",
        library: "EditorLibName",
        symbol: "acacia_editor_host_create",
    },
    ExcludedManagedImport {
        path: "dotnet/Acacia/Editor/NativeEditorHost.cs",
        library: "EditorLibName",
        symbol: "acacia_editor_host_destroy",
    },
    ExcludedManagedImport {
        path: "dotnet/Acacia/Editor/NativeEditorHost.cs",
        library: "EditorLibName",
        symbol: "acacia_editor_host_dispatch_json",
    },
    ExcludedManagedImport {
        path: "dotnet/Acacia/Editor/NativeEditorHost.cs",
        library: "EditorLibName",
        symbol: "acacia_editor_host_free_buffer",
    },
    ExcludedManagedImport {
        path: "dotnet/Acacia/Engine/Tests/NativePluginPInvokeTests.cs",
        library: "PluginName",
        symbol: "add",
    },
];

const RUNTIME_LIBRARY_EXPRESSIONS: &[&str] = &[
    "\"acacia_ffi\"",
    "BindgenLibName",
    "LibName",
    "LibraryName",
    "NetLibName",
    "WorldNetLibName",
];

const DYNAMICALLY_RESOLVED_EXPORTS: &[&str] = &[
    "acacia_ffi_main_program_marker",
    "acacia_http_abi_v1",
    "acacia_http_server_status",
    "acacia_net_authenticated_abi_v1",
];

const ERROR_IMPORT_LOCATIONS: &[&str] = &[
    "dotnet/Acacia/Engine/Http/HttpNativeInterop.cs|LibraryName",
    "dotnet/Acacia/Engine/NativeMethods.g.cs|BindgenLibName",
    "dotnet/Acacia/Engine/NativeMethodsNet.cs|WorldNetLibName",
];

pub(super) fn validate_managed_export_inventory(
    root: &Path,
    generated_declarations: &BTreeMap<String, usize>,
    generated_references: &BTreeMap<String, usize>,
    imports: &[ManagedImport],
) -> Vec<String> {
    let mut errors = Vec::new();
    validate_generated_retention(generated_declarations, generated_references, &mut errors);

    let supplemental_path = root.join("crates/acacia-runtime/src/ffi_exports/supplemental.rs");
    let supplemental_source = match fs::read_to_string(&supplemental_path) {
        Ok(source) => source,
        Err(error) => {
            errors.push(format!(
                "cannot read supplemental retention source {}: {error}",
                supplemental_path.display()
            ));
            return errors;
        }
    };
    let supplemental = match parse_supplemental_retention(&supplemental_source, &|module| {
        domain_table_exports(root, module)
    }) {
        Ok(symbols) => symbols,
        Err(error) => {
            errors.push(format!("supplemental retention parser failed: {error}"));
            return errors;
        }
    };

    let runtime_imports = select_runtime_imports(root, imports, &mut errors);
    let managed_symbols = validate_managed_duplicates(root, &runtime_imports, &mut errors);
    validate_dynamic_exports(root, &managed_symbols, &mut errors);
    let direct = directly_retained_exports(root, &mut errors);
    let mut dynamic: BTreeSet<String> = DYNAMICALLY_RESOLVED_EXPORTS
        .iter()
        .map(|symbol| (*symbol).to_owned())
        .collect();
    dynamic.extend(test_resolved_exports(root, &supplemental, &mut errors));
    validate_retained_parity(
        &managed_symbols,
        generated_references,
        &supplemental,
        &direct,
        &dynamic,
        &mut errors,
    );
    errors
}

/// The test exports that managed tests look up by name. Only test builds retain
/// some of these, so tests resolve them at run time instead of importing them.
fn test_resolved_exports(
    root: &Path,
    supplemental: &BTreeMap<String, Vec<usize>>,
    errors: &mut Vec<String>,
) -> BTreeSet<String> {
    let tests = root.join("dotnet/Acacia/Engine/Tests");
    let mut paths = Vec::new();
    if let Err(error) = collect_csharp_paths(&tests, &mut paths) {
        errors.push(format!(
            "cannot walk managed tests {}: {error}",
            tests.display()
        ));
    }
    let mut sources = Vec::with_capacity(paths.len());
    for path in paths {
        match fs::read_to_string(&path) {
            Ok(source) => sources.push(source),
            Err(error) => errors.push(format!(
                "cannot read managed test {}: {error}",
                path.display()
            )),
        }
    }
    named_test_exports(supplemental, &sources)
}

/// A test export nothing names is dead, so it stays an error.
fn named_test_exports(
    supplemental: &BTreeMap<String, Vec<usize>>,
    sources: &[String],
) -> BTreeSet<String> {
    supplemental
        .keys()
        .filter(|symbol| symbol.starts_with("acacia_test_"))
        .filter(|symbol| {
            let quoted = format!("\"{symbol}\"");
            sources.iter().any(|source| source.contains(&quoted))
        })
        .cloned()
        .collect()
}

fn validate_generated_retention(
    declarations: &BTreeMap<String, usize>,
    references: &BTreeMap<String, usize>,
    errors: &mut Vec<String>,
) {
    let symbols = declarations
        .keys()
        .chain(references.keys())
        .collect::<BTreeSet<_>>();
    if symbols.is_empty() {
        errors.push("generated retention parser found no symbols".to_owned());
    }
    for symbol in symbols {
        match declarations.get(symbol) {
            Some(1) => {}
            Some(count) => errors.push(format!(
                "generated retention declares {symbol} {count} times"
            )),
            None => errors.push(format!(
                "generated retention references undeclared symbol {symbol}"
            )),
        }
        match references.get(symbol) {
            Some(1) => {}
            Some(count) => errors.push(format!(
                "generated retention references {symbol} {count} times"
            )),
            None => errors.push(format!(
                "generated retention declares unreferenced symbol {symbol}"
            )),
        }
    }
}

fn select_runtime_imports<'a>(
    root: &Path,
    imports: &'a [ManagedImport],
    errors: &mut Vec<String>,
) -> Vec<&'a ManagedImport> {
    let mut exclusion_counts = vec![0_usize; NON_RUNTIME_IMPORTS.len()];
    let mut selected = Vec::new();
    for import in imports {
        let source = relative_source(root, &import.source);
        let excluded = NON_RUNTIME_IMPORTS.iter().position(|expected| {
            source == expected.path
                && import.library == expected.library
                && import.symbol == expected.symbol
        });
        if let Some(index) = excluded {
            exclusion_counts[index] += 1;
        } else {
            selected.push(import);
        }
    }
    for (expected, count) in NON_RUNTIME_IMPORTS.iter().zip(exclusion_counts) {
        if count != 1 {
            errors.push(format!(
                "non-runtime import exception {}|{}|{} matched {count} declarations",
                expected.path, expected.library, expected.symbol
            ));
        }
    }
    validate_library_constants(root, errors);
    if selected.is_empty() {
        errors.push("managed import parser found no runtime imports".to_owned());
    }
    selected
}

fn validate_library_constants(root: &Path, errors: &mut Vec<String>) {
    let contracts = [
        (
            "dotnet/Acacia/Engine/NativeMethods.g.cs",
            "const string BindgenLibName = \"acacia_web_bridge\";",
        ),
        (
            "dotnet/Acacia/Engine/NativeMethods.g.cs",
            "const string BindgenLibName = \"acacia_ffi\";",
        ),
        (
            "dotnet/Acacia/Engine/NativeMethodsNet.cs",
            "const string NetLibName = \"acacia_net\";",
        ),
        (
            "dotnet/Acacia/Engine/NativeMethodsNet.cs",
            "const string WorldNetLibName = \"acacia_web_bridge\";",
        ),
        (
            "dotnet/Acacia/Engine/NativeMethodsNet.cs",
            "const string WorldNetLibName = NetLibName;",
        ),
        (
            "dotnet/Acacia/Engine/Lighting2D/NativeMethodsLight2D.cs",
            "const string LibName = \"acacia_web_bridge\";",
        ),
        (
            "dotnet/Acacia/Engine/Lighting2D/NativeMethodsLight2D.cs",
            "const string LibName = \"acacia_ffi\";",
        ),
        (
            "dotnet/Acacia/Engine/Http/HttpNativeInterop.cs",
            "const string LibraryName = \"acacia_http\";",
        ),
        (
            "dotnet/Acacia/Editor/NativeEditorHost.cs",
            "const string EditorLibName = \"acacia_editor\";",
        ),
        (
            "dotnet/Acacia/Engine/Tests/NativePluginPInvokeTests.cs",
            "const string PluginName = \"test_plugin\";",
        ),
    ];
    for (path, declaration) in contracts {
        let source = match fs::read_to_string(root.join(path)) {
            Ok(source) => source,
            Err(error) => {
                errors.push(format!("cannot verify library contract {path}: {error}"));
                continue;
            }
        };
        let count = source.matches(declaration).count();
        if count != 1 {
            errors.push(format!(
                "library contract `{declaration}` appears {count} times in {path}"
            ));
        }
    }
}

fn validate_managed_duplicates(
    root: &Path,
    imports: &[&ManagedImport],
    errors: &mut Vec<String>,
) -> BTreeSet<String> {
    let mut occurrences = BTreeMap::<String, Vec<String>>::new();
    for import in imports {
        if !import.cdecl {
            errors.push(format!(
                "runtime import {}:{} for {} does not declare the C calling convention",
                relative_source(root, &import.source),
                import.line,
                import.symbol
            ));
        }
        if !RUNTIME_LIBRARY_EXPRESSIONS.contains(&import.library.as_str()) {
            errors.push(format!(
                "runtime import {}:{} uses unknown library expression {}",
                relative_source(root, &import.source),
                import.line,
                import.library
            ));
        }
        if !import.symbol.starts_with("acacia_") {
            errors.push(format!(
                "runtime import {}:{} [{}] has non-Acacia symbol {}",
                relative_source(root, &import.source),
                import.line,
                import.library,
                import.symbol
            ));
        }
        occurrences
            .entry(import.symbol.clone())
            .or_default()
            .push(format!(
                "{}|{}",
                relative_source(root, &import.source),
                import.library
            ));
    }
    for (symbol, locations) in &mut occurrences {
        locations.sort();
        let allowed = match symbol.as_str() {
            "acacia_clear_error" | "acacia_get_last_error" => Some(ERROR_IMPORT_LOCATIONS),
            _ => None,
        };
        match allowed {
            Some(expected) if locations == expected => {}
            Some(expected) => errors.push(format!(
                "managed import {symbol} locations differ: expected {expected:?}, found {locations:?}"
            )),
            None if locations.len() == 1 => {}
            None => errors.push(format!(
                "managed import {symbol} is declared {} times at {locations:?}",
                locations.len()
            )),
        }
    }
    occurrences.into_keys().collect()
}

fn validate_dynamic_exports(root: &Path, managed: &BTreeSet<String>, errors: &mut Vec<String>) {
    let resolver_path = root.join("dotnet/Acacia/Engine/NativeLibraryResolver.cs");
    let resolver = match fs::read_to_string(&resolver_path) {
        Ok(source) => source,
        Err(error) => {
            errors.push(format!(
                "cannot read dynamic export resolver {}: {error}",
                resolver_path.display()
            ));
            return;
        }
    };
    for symbol in DYNAMICALLY_RESOLVED_EXPORTS {
        if managed.contains(*symbol) {
            errors.push(format!(
                "dynamic-only export exception {symbol} now has a managed native import declaration"
            ));
        }
        let quoted = format!("\"{symbol}\"");
        let occurrences = resolver.matches(&quoted).count();
        if occurrences != 1 {
            errors.push(format!(
                "dynamic-only export exception {symbol} appears {occurrences} times in NativeLibraryResolver.cs"
            ));
        }
    }
}

fn directly_retained_exports(root: &Path, errors: &mut Vec<String>) -> BTreeSet<String> {
    let path = root.join("crates/acacia-runtime/src/ffi_exports.rs");
    let source = match fs::read_to_string(&path) {
        Ok(source) => source,
        Err(error) => {
            errors.push(format!(
                "cannot read direct retention source {}: {error}",
                path.display()
            ));
            return BTreeSet::new();
        }
    };
    let contracts = [(
        "acacia_ffi_main_program_marker",
        "retain_ffi_symbol(acacia_script_cs::acacia_ffi_main_program_marker as *const () as usize);",
    )];
    let mut symbols = BTreeSet::new();
    for (symbol, expression) in contracts {
        let count = source.matches(expression).count();
        if count != 1 {
            errors.push(format!(
                "direct retention expression `{expression}` appears {count} times in {}",
                path.display()
            ));
        } else {
            symbols.insert(symbol.to_owned());
        }
    }
    symbols
}

fn validate_retained_parity(
    managed: &BTreeSet<String>,
    generated: &BTreeMap<String, usize>,
    supplemental: &BTreeMap<String, Vec<usize>>,
    direct: &BTreeSet<String>,
    dynamic: &BTreeSet<String>,
    errors: &mut Vec<String>,
) {
    for (symbol, lines) in supplemental {
        if lines.len() != 1 {
            errors.push(format!(
                "supplemental retention references {symbol} {} times on lines {lines:?}",
                lines.len()
            ));
        }
    }
    validate_single_retention_source(generated, supplemental, direct, errors);

    let retained = generated
        .keys()
        .chain(supplemental.keys())
        .chain(direct)
        .cloned()
        .collect::<BTreeSet<_>>();
    let expected = managed.union(dynamic).cloned().collect::<BTreeSet<_>>();
    for symbol in expected.difference(&retained) {
        errors.push(format!(
            "managed or dynamically resolved export {symbol} is not retained"
        ));
    }
    for symbol in retained.difference(&expected) {
        errors.push(format!(
            "retained export {symbol} has no managed import or dynamic-resolution contract"
        ));
    }
}

/// Report every symbol retained from more than one source, once.
///
/// Retention has three sources and a symbol belongs to exactly one of them.
/// The fault is the symbol having several, not each pair it forms: reporting
/// pairs turns one duplicated symbol into three errors, and would turn it into
/// six once a domain table joins the supplemental source.
fn validate_single_retention_source(
    generated: &BTreeMap<String, usize>,
    supplemental: &BTreeMap<String, Vec<usize>>,
    direct: &BTreeSet<String>,
    errors: &mut Vec<String>,
) {
    let mut sources = BTreeMap::<&String, Vec<&str>>::new();
    for symbol in generated.keys() {
        sources.entry(symbol).or_default().push("generated");
    }
    for symbol in supplemental.keys() {
        sources.entry(symbol).or_default().push("supplemental");
    }
    for symbol in direct {
        sources.entry(symbol).or_default().push("direct");
    }
    for (symbol, sources) in sources {
        if sources.len() > 1 {
            errors.push(format!(
                "retention symbol {symbol} is retained from {} sources: {}",
                sources.len(),
                sources.join(", ")
            ));
        }
    }
}

fn relative_source(root: &Path, source: &Path) -> String {
    source
        .strip_prefix(root)
        .unwrap_or(source)
        .to_string_lossy()
        .replace('\\', "/")
}

#[cfg(test)]
#[path = "export_inventory_tests.rs"]
mod tests;
