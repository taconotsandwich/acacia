use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use super::managed_imports::{ManagedImport, ManagedSlot, csharp_paths, split_function_pointer};

const BLITTABLE_PRIMITIVES: &[&str] = &[
    "void", "float", "double", "byte", "sbyte", "short", "ushort", "int", "uint", "long", "ulong",
    "nint", "nuint", "IntPtr", "UIntPtr",
];

const INTEGRAL_ENUM_BASES: &[&str] = &[
    "byte", "sbyte", "short", "ushort", "int", "uint", "long", "ulong",
];

const UTF8_STRING_MARSHALLING: &[&str] = &[
    "StringMarshalling.Utf8",
    "System.Runtime.InteropServices.StringMarshalling.Utf8",
];

const UTF8_STRING_MARSHAL_AS: &str = "UnmanagedType.LPUTF8Str";

const ONE_BYTE_MARSHAL_AS: &[&str] = &["UnmanagedType.U1", "UnmanagedType.I1"];

const ENGINE_PROJECT: &str = "dotnet/Acacia/Engine";

const ENGINE_EXCLUDED_SUBTREES: &[&str] = &["Tests", "Benchmarks", "PackageSurfaceVerifier"];

const DISABLE_RUNTIME_MARSHALLING: &[&str] = &[
    "[assembly: DisableRuntimeMarshalling]",
    "[assembly: DisableRuntimeMarshallingAttribute]",
    "[assembly: System.Runtime.CompilerServices.DisableRuntimeMarshalling]",
    "[assembly: System.Runtime.CompilerServices.DisableRuntimeMarshallingAttribute]",
];

pub(crate) fn collect_blittable_types(root: &Path) -> Result<BTreeSet<String>, String> {
    let mut types = BTreeSet::new();
    for path in csharp_paths(root)? {
        let source = fs::read_to_string(&path).map_err(|error| error.to_string())?;
        scan_blittable_types(&source, &mut types);
    }
    if types.is_empty() {
        return Err(format!(
            "{} declares no blittable interop types",
            root.display()
        ));
    }
    Ok(types)
}

fn scan_blittable_types(source: &str, types: &mut BTreeSet<String>) {
    let mut sequential = false;
    for line in source.lines().map(str::trim) {
        if line.contains("[StructLayout(LayoutKind.Sequential)]") {
            sequential = true;
            continue;
        }
        if line.is_empty()
            || line.starts_with('[')
            || line.starts_with("//")
            || line.starts_with('#')
        {
            continue;
        }
        let tokens = line.split_whitespace().collect::<Vec<_>>();
        if let Some(index) = tokens.iter().position(|token| *token == "struct") {
            if sequential && let Some(name) = tokens.get(index + 1) {
                types.insert(declared_name(name));
            }
        } else if let Some(index) = tokens.iter().position(|token| *token == "enum") {
            let base = tokens.get(index + 3).copied().unwrap_or_default();
            if tokens.get(index + 2).copied() == Some(":")
                && INTEGRAL_ENUM_BASES.contains(&base)
                && let Some(name) = tokens.get(index + 1)
            {
                types.insert(declared_name(name));
            }
        }
        sequential = false;
    }
}

fn declared_name(token: &str) -> String {
    token.trim_end_matches([':', '{']).to_owned()
}

pub(crate) fn validate_runtime_marshalling_disabled(root: &Path) -> Vec<String> {
    let project = root.join(ENGINE_PROJECT);
    let paths = match csharp_paths(&project) {
        Ok(paths) => paths,
        Err(error) => return vec![format!("read {ENGINE_PROJECT} sources: {error}")],
    };

    let mut declarations = Vec::new();
    for path in paths {
        let relative = path.strip_prefix(&project).unwrap_or(&path);
        let compiled = !relative
            .iter()
            .any(|segment| ENGINE_EXCLUDED_SUBTREES.iter().any(|name| segment == *name));
        let source = match fs::read_to_string(&path) {
            Ok(source) => source,
            Err(error) => return vec![format!("read {}: {error}", path.display())],
        };
        let count = count_runtime_marshalling_declarations(&source);
        if count == 0 {
            continue;
        }
        let location = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        if !compiled {
            return vec![format!(
                "{location} declares DisableRuntimeMarshalling outside the compiled engine assembly"
            )];
        }
        for _ in 0..count {
            declarations.push(location.clone());
        }
    }

    match declarations.len() {
        1 => Vec::new(),
        0 => vec![format!(
            "{ENGINE_PROJECT} must declare [assembly: DisableRuntimeMarshalling]: every native import is source-generated and blittable, so runtime marshalling must stay off"
        )],
        _ => vec![format!(
            "{ENGINE_PROJECT} declares DisableRuntimeMarshalling {} times: {}",
            declarations.len(),
            declarations.join(", ")
        )],
    }
}

fn count_runtime_marshalling_declarations(source: &str) -> usize {
    source
        .lines()
        .map(str::trim)
        .filter(|line| DISABLE_RUNTIME_MARSHALLING.contains(line))
        .count()
}

pub(crate) fn validate_import_marshalling(
    root: &Path,
    imports: &[ManagedImport],
    blittable: &BTreeSet<String>,
) -> Vec<String> {
    let mut errors = Vec::new();
    for import in imports {
        let location = format!(
            "{}:{}",
            import
                .source
                .strip_prefix(root)
                .unwrap_or(&import.source)
                .to_string_lossy()
                .replace('\\', "/"),
            import.line
        );
        let utf8_import = import
            .string_marshalling
            .as_deref()
            .is_some_and(|value| UTF8_STRING_MARSHALLING.contains(&value));
        let slots = std::iter::once((&import.returns, "return"))
            .chain(import.params.iter().map(|param| (param, "parameter")));
        let mut strings = 0_usize;
        for (slot, role) in slots {
            if slot.ty == "string" {
                strings += 1;
            }
            validate_slot(
                &location,
                import,
                role,
                slot,
                utf8_import,
                blittable,
                &mut errors,
            );
        }
        match import.string_marshalling.as_deref() {
            Some(value) if !utf8_import => errors.push(format!(
                "{location} import {} declares unmodelled StringMarshalling {value}",
                import.symbol
            )),
            Some(_) if strings == 0 => errors.push(format!(
                "{location} import {} declares StringMarshalling without a string parameter or return",
                import.symbol
            )),
            _ => {}
        }
    }
    errors
}

fn validate_slot(
    location: &str,
    import: &ManagedImport,
    role: &str,
    slot: &ManagedSlot,
    utf8_import: bool,
    blittable: &BTreeSet<String>,
    errors: &mut Vec<String>,
) {
    let symbol = &import.symbol;
    match slot.ty.as_str() {
        "string" => {
            let utf8_slot = slot.marshal_as.as_deref() == Some(UTF8_STRING_MARSHAL_AS);
            if let Some(value) = slot.marshal_as.as_deref().filter(|_| !utf8_slot) {
                errors.push(format!(
                    "{location} import {symbol} marshals a string {role} as unmodelled {value}"
                ));
            } else if !utf8_import && !utf8_slot {
                errors.push(format!(
                    "{location} import {symbol} passes a string {role} without StringMarshalling.Utf8"
                ));
            }
        }
        "bool" => match slot.marshal_as.as_deref() {
            Some(value) if ONE_BYTE_MARSHAL_AS.contains(&value) => {}
            Some(value) => errors.push(format!(
                "{location} import {symbol} marshals a bool {role} as {value} instead of one byte"
            )),
            None => errors.push(format!(
                "{location} import {symbol} passes a bool {role} without explicit one-byte marshalling"
            )),
        },
        ty => {
            if let Some(value) = slot.marshal_as.as_deref() {
                errors.push(format!(
                    "{location} import {symbol} declares unmodelled MarshalAs({value}) on a {ty} {role}"
                ));
            }
            if !is_blittable(ty, blittable) {
                errors.push(format!(
                    "{location} import {symbol} crosses the boundary with non-blittable {ty} {role}"
                ));
            }
        }
    }
}

fn is_blittable(ty: &str, blittable: &BTreeSet<String>) -> bool {
    // A function pointer is an address; what it passes must cross unmarshalled too.
    if let Some((_, types)) = split_function_pointer(ty) {
        return types.iter().all(|inner| is_blittable(inner, blittable));
    }
    let base = ty.trim_end_matches('*');
    !base.is_empty() && (BLITTABLE_PRIMITIVES.contains(&base) || blittable.contains(base))
}

#[cfg(test)]
#[path = "marshalling_tests.rs"]
mod tests;
