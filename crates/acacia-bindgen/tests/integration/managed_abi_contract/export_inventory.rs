use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use super::managed_imports::ManagedImport;
use super::package_ffi_retention::parse_package_ffi_unmodeled_exports;

struct ExcludedManagedImport {
    path: &'static str,
    library: &'static str,
    symbol: &'static str,
}

const NON_RUNTIME_IMPORTS: &[ExcludedManagedImport] = &[
    ExcludedManagedImport {
        path: "dotnet/Acacia/Editor/NativeEditorHostTransport.cs",
        library: "EditorLibName",
        symbol: "acacia_editor_host_create",
    },
    ExcludedManagedImport {
        path: "dotnet/Acacia/Editor/NativeEditorHostTransport.cs",
        library: "EditorLibName",
        symbol: "acacia_editor_host_destroy",
    },
    ExcludedManagedImport {
        path: "dotnet/Acacia/Editor/NativeEditorHostTransport.cs",
        library: "EditorLibName",
        symbol: "acacia_editor_host_dispatch_json",
    },
    ExcludedManagedImport {
        path: "dotnet/Acacia/Editor/NativeEditorHostTransport.cs",
        library: "EditorLibName",
        symbol: "acacia_editor_host_free_buffer",
    },
    ExcludedManagedImport {
        path: "dotnet/Acacia/Engine/Tests/NativePluginPInvokeTests.cs",
        library: "PluginName",
        symbol: "add",
    },
    ExcludedManagedImport {
        path: "dotnet/Acacia/Engine/NativeMethods.g.cs",
        library: "\"acacia_web_bridge\"",
        symbol: "acacia_web_fixed_arena_read",
    },
    ExcludedManagedImport {
        path: "dotnet/Acacia/Engine/NativeMethods.g.cs",
        library: "\"acacia_web_bridge\"",
        symbol: "acacia_web_fixed_arena_write",
    },
];

const RUNTIME_LIBRARY_EXPRESSIONS: &[&str] = &[
    "\"acacia_ffi\"",
    "BindgenLibName",
    "HttpServerLibName",
    "NetLibName",
    "WorldNetLibName",
];

const DYNAMICALLY_RESOLVED_EXPORTS: &[(&str, &str)] = &[
    (
        "acacia_ffi_main_program_marker",
        "dotnet/Acacia/Engine/NativeLibraryResolver.cs",
    ),
    (
        "acacia_http_server_abi",
        "dotnet/Acacia/Engine/NativeLibraryResolver.cs",
    ),
    (
        "acacia_http_server_status",
        "dotnet/Acacia/Engine/NativeLibraryResolver.cs",
    ),
    (
        "acacia_net_authenticated_abi",
        "dotnet/Acacia/Engine/NativeLibraryResolver.cs",
    ),
    (
        "acacia_test_package_ffi_register",
        "dotnet/Acacia/Engine/Tests/NativeFfiFixture.cs",
    ),
];

const ERROR_IMPORT_LOCATIONS: &[&str] = &[
    "dotnet/Acacia/Engine/NativeMethods.g.cs|BindgenLibName",
    "dotnet/Acacia/Engine/NativeMethods.g.cs|HttpServerLibName",
    "dotnet/Acacia/Engine/NativeMethods.g.cs|WorldNetLibName",
];

pub(super) fn validate_managed_export_inventory(
    root: &Path,
    generated_declarations: &BTreeMap<String, usize>,
    generated_references: &BTreeMap<String, usize>,
    imports: &[ManagedImport],
) -> Vec<String> {
    let mut errors = Vec::new();
    validate_generated_retention(generated_declarations, generated_references, &mut errors);

    let mut package_ffi_exports = BTreeMap::<String, Vec<usize>>::new();
    if let Err(error) = parse_package_ffi_unmodeled_exports(root, generated_references, &mut package_ffi_exports) {
        errors.push(format!("package FFI retention parser failed: {error}"));
    }

    let runtime_imports = select_runtime_imports(root, imports, &mut errors);
    let managed_symbols = validate_managed_duplicates(root, &runtime_imports, &mut errors);
    validate_dynamic_exports(root, &managed_symbols, &mut errors);
    let direct = directly_retained_exports(root, &mut errors);
    let dynamic = DYNAMICALLY_RESOLVED_EXPORTS
        .iter()
        .map(|(symbol, _)| (*symbol).to_owned())
        .collect();
    validate_retained_parity(
        &managed_symbols,
        generated_references,
        &package_ffi_exports,
        &direct,
        &dynamic,
        &mut errors,
    );
    errors
}

fn validate_generated_retention(
    declarations: &BTreeMap<String, usize>,
    references: &BTreeMap<String, usize>,
    errors: &mut Vec<String>,
) {
    let symbols = declarations.keys().chain(references.keys()).collect::<BTreeSet<_>>();
    if symbols.is_empty() {
        errors.push("generated retention parser found no symbols".to_owned());
    }
    for symbol in symbols {
        match declarations.get(symbol) {
            Some(1) => {}
            Some(count) => errors.push(format!("generated retention declares {symbol} {count} times")),
            None => errors.push(format!("generated retention references undeclared symbol {symbol}")),
        }
        match references.get(symbol) {
            Some(1) => {}
            Some(count) => errors.push(format!("generated retention references {symbol} {count} times")),
            None => errors.push(format!("generated retention declares unreferenced symbol {symbol}")),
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
            source == expected.path && import.library == expected.library && import.symbol == expected.symbol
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
            "dotnet/Acacia/Engine/NativeMethods.g.cs",
            "const string NetLibName = \"acacia_net\";",
        ),
        (
            "dotnet/Acacia/Engine/NativeMethods.g.cs",
            "const string WorldNetLibName = \"acacia_web_bridge\";",
        ),
        (
            "dotnet/Acacia/Engine/NativeMethods.g.cs",
            "const string WorldNetLibName = NetLibName;",
        ),
        (
            "dotnet/Acacia/Engine/NativeMethods.g.cs",
            "const string HttpServerLibName = \"acacia_http_server\";",
        ),
        (
            "dotnet/Acacia/Editor/NativeEditorHostTransport.cs",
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

fn validate_managed_duplicates(root: &Path, imports: &[&ManagedImport], errors: &mut Vec<String>) -> BTreeSet<String> {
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
        occurrences.entry(import.symbol.clone()).or_default().push(format!(
            "{}|{}",
            relative_source(root, &import.source),
            import.library
        ));
    }
    for (symbol, locations) in &mut occurrences {
        locations.sort();
        let allowed = match symbol.as_str() {
            "acacia_error_clear" | "acacia_error_get_last" => Some(ERROR_IMPORT_LOCATIONS),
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
    for (symbol, path) in DYNAMICALLY_RESOLVED_EXPORTS {
        let resolver = match fs::read_to_string(root.join(path)) {
            Ok(source) => source,
            Err(error) => {
                errors.push(format!("cannot read dynamic export resolver {path}: {error}"));
                continue;
            }
        };
        if managed.contains(*symbol) {
            errors.push(format!(
                "dynamic-only export exception {symbol} now has a managed native import declaration"
            ));
        }
        let quoted = format!("\"{symbol}\"");
        let occurrences = resolver.matches(&quoted).count();
        if occurrences != 1 {
            errors.push(format!(
                "dynamic-only export exception {symbol} appears {occurrences} times in {path}"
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
    let contracts = [
        (
            Some("acacia_ffi_main_program_marker"),
            "retain_ffi_symbol(acacia_script_cs::acacia_ffi_main_program_marker as *const () as usize);",
        ),
        (
            None,
            "retain_ffi_symbol(crate::package_ffi::register as *const () as usize);",
        ),
        (
            Some("acacia_test_package_ffi_register"),
            "retain_ffi_symbol(crate::package_ffi::acacia_test_package_ffi_register as *const () as usize);",
        ),
        (
            Some("acacia_test_world_install"),
            "retain_ffi_symbol(crate::test_world::acacia_test_world_install as *const () as usize);",
        ),
        (
            Some("acacia_test_world_register_component"),
            "retain_ffi_symbol(crate::test_world::acacia_test_world_register_component as *const () as usize);",
        ),
        (
            Some("acacia_test_world_uninstall"),
            "retain_ffi_symbol(crate::test_world::acacia_test_world_uninstall as *const () as usize);",
        ),
        (
            Some("acacia_test_world_assemble_renderers"),
            "retain_ffi_symbol(crate::test_world::acacia_test_world_assemble_renderers as *const () as usize);",
        ),
        (
            Some("acacia_test_world_drain_dropped_handles"),
            "retain_ffi_symbol(crate::test_world::acacia_test_world_drain_dropped_handles as *const () as usize);",
        ),
        (
            Some("acacia_test_compute_readback_world_install"),
            "retain_ffi_symbol(crate::test_world::acacia_test_compute_readback_world_install as *const () as usize);",
        ),
        (
            Some("acacia_test_compute_readback_world_uninstall"),
            "retain_ffi_symbol(crate::test_world::acacia_test_compute_readback_world_uninstall as *const () as usize);",
        ),
        (
            Some("acacia_test_compute_readback_step"),
            "retain_ffi_symbol(crate::test_world::acacia_test_compute_readback_step as *const () as usize);",
        ),
        (
            Some("acacia_test_compute_readback_fill_texture"),
            "retain_ffi_symbol(crate::test_world::acacia_test_compute_readback_fill_texture as *const () as usize);",
        ),
        (
            Some("acacia_test_world_load_float_curve"),
            "retain_ffi_symbol(crate::test_world::acacia_test_world_load_float_curve as *const () as usize);",
        ),
        (
            Some("acacia_test_world_load_zone_profile"),
            "retain_ffi_symbol(crate::test_world::acacia_test_world_load_zone_profile as *const () as usize);",
        ),
    ];
    let mut symbols = BTreeSet::new();
    for (symbol, expression) in contracts {
        let count = source.matches(expression).count();
        if count != 1 {
            errors.push(format!(
                "direct retention expression `{expression}` appears {count} times in {}",
                path.display()
            ));
        } else if let Some(symbol) = symbol {
            symbols.insert(symbol.to_owned());
        }
    }
    symbols
}

fn validate_retained_parity(
    managed: &BTreeSet<String>,
    generated: &BTreeMap<String, usize>,
    package_ffi: &BTreeMap<String, Vec<usize>>,
    direct: &BTreeSet<String>,
    dynamic: &BTreeSet<String>,
    errors: &mut Vec<String>,
) {
    for (symbol, lines) in package_ffi {
        if lines.len() != 1 {
            errors.push(format!(
                "package FFI retention references {symbol} {} times on lines {lines:?}",
                lines.len()
            ));
        }
    }
    validate_single_retention_source(generated, package_ffi, direct, errors);

    let retained = generated
        .keys()
        .chain(package_ffi.keys())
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
/// pairs turns one duplicated symbol into three errors.
fn validate_single_retention_source(
    generated: &BTreeMap<String, usize>,
    package_ffi: &BTreeMap<String, Vec<usize>>,
    direct: &BTreeSet<String>,
    errors: &mut Vec<String>,
) {
    let mut sources = BTreeMap::<&String, Vec<&str>>::new();
    for symbol in generated.keys() {
        sources.entry(symbol).or_default().push("generated");
    }
    for symbol in package_ffi.keys() {
        sources.entry(symbol).or_default().push("package_ffi");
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
