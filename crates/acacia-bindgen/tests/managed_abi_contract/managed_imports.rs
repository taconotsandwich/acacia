use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum AbiType {
    Void,
    Pointer,
    F32,
    F64,
    U8,
    U16,
    U32,
    U64,
    I32,
    I64,
    Usize,
    Named(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct AbiSignature {
    pub(crate) returns: AbiType,
    pub(crate) params: Vec<AbiType>,
}

#[derive(Clone, Debug)]
pub(crate) struct ManagedImport {
    pub(crate) library: String,
    pub(crate) symbol: String,
    pub(crate) signature: AbiSignature,
    pub(crate) cdecl: bool,
    pub(crate) source: PathBuf,
    pub(crate) line: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ImportKind {
    Library,
    Dll,
}

impl ImportKind {
    const ALL: [Self; 2] = [Self::Library, Self::Dll];

    fn attribute(self) -> &'static str {
        match self {
            Self::Library => "LibraryImport",
            Self::Dll => "DllImport",
        }
    }

    fn declaration_modifier(self) -> &'static str {
        match self {
            Self::Library => "partial",
            Self::Dll => "extern",
        }
    }

    fn from_attribute(attribute: &str) -> Option<Self> {
        let name = attribute
            .strip_prefix('[')?
            .split_once('(')?
            .0
            .trim()
            .rsplit(['.', ':'])
            .find(|part| !part.is_empty())?;
        let name = name.strip_suffix("Attribute").unwrap_or(name);
        match name {
            "LibraryImport" => Some(Self::Library),
            "DllImport" => Some(Self::Dll),
            _ => None,
        }
    }

    fn marker_count(self, source: &str) -> usize {
        match self {
            Self::Library => {
                source.matches("LibraryImport(").count()
                    + source.matches("LibraryImportAttribute(").count()
            }
            Self::Dll => {
                source.matches("DllImport(").count() + source.matches("DllImportAttribute(").count()
            }
        }
    }
}

struct PendingImport {
    kind: ImportKind,
    library: String,
    entrypoint: Option<String>,
    cdecl: bool,
    line: usize,
}

struct PendingAttribute {
    kind: ImportKind,
    source: String,
    line: usize,
}

pub(crate) fn collect_managed_imports(root: &Path) -> Result<Vec<ManagedImport>, String> {
    let mut paths = Vec::new();
    collect_csharp_paths(root, &mut paths).map_err(|error| error.to_string())?;
    paths.sort();

    let mut imports = Vec::new();
    for path in paths {
        let source = fs::read_to_string(&path).map_err(|error| error.to_string())?;
        parse_managed_imports(&path, &source, &mut imports)?;
    }
    Ok(imports)
}

fn collect_csharp_paths(root: &Path, paths: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            if path
                .file_name()
                .is_some_and(|name| matches!(name.to_str(), Some("bin" | "obj")))
            {
                continue;
            }
            collect_csharp_paths(&path, paths)?;
        } else if path.extension().is_some_and(|extension| extension == "cs") {
            paths.push(path);
        }
    }
    Ok(())
}

pub(crate) fn parse_managed_imports(
    path: &Path,
    source: &str,
    imports: &mut Vec<ManagedImport>,
) -> Result<(), String> {
    let expected_imports = ImportKind::ALL
        .iter()
        .map(|kind| kind.marker_count(source))
        .sum::<usize>();
    let initial_imports = imports.len();
    let mut pending_import: Option<PendingImport> = None;
    let mut pending_attribute: Option<PendingAttribute> = None;
    let mut declaration_attribute = false;
    let mut declaration = String::new();

    for (line_index, line) in source.lines().enumerate() {
        let trimmed = line.trim();
        if let Some(attribute) = pending_attribute.as_mut() {
            attribute.source.push(' ');
            attribute.source.push_str(trimmed);
            if !trimmed.ends_with(")]") {
                continue;
            }
            let attribute = pending_attribute
                .take()
                .expect("pending attribute checked above");
            pending_import = Some(
                parse_pending_import(&attribute.source, attribute.kind, attribute.line)
                    .map_err(|error| format!("{}:{}: {error}", path.display(), attribute.line))?,
            );
            declaration.clear();
            declaration_attribute = false;
            continue;
        }
        if let Some(kind) = ImportKind::from_attribute(trimmed) {
            if pending_import.is_some() {
                return Err(format!(
                    "{} contains adjacent native import attributes without a declaration",
                    path.display()
                ));
            }
            if !trimmed.ends_with(")]") {
                pending_attribute = Some(PendingAttribute {
                    kind,
                    source: trimmed.to_owned(),
                    line: line_index + 1,
                });
                continue;
            }
            pending_import = Some(
                parse_pending_import(trimmed, kind, line_index + 1)
                    .map_err(|error| format!("{}:{}: {error}", path.display(), line_index + 1))?,
            );
            declaration.clear();
            declaration_attribute = false;
            continue;
        }
        let Some(pending) = pending_import.as_mut() else {
            continue;
        };
        if declaration.is_empty() {
            if declaration_attribute {
                if pending.kind == ImportKind::Library && trimmed.contains("CallConvCdecl") {
                    pending.cdecl = true;
                }
                declaration_attribute = !trimmed.ends_with(']');
                continue;
            }
            if trimmed.starts_with('[') {
                if pending.kind == ImportKind::Library && trimmed.contains("CallConvCdecl") {
                    pending.cdecl = true;
                }
                declaration_attribute = !trimmed.ends_with(']');
                continue;
            }
            if is_declaration_trivia(trimmed) {
                continue;
            }
        }

        if !declaration.is_empty() {
            declaration.push(' ');
        }
        declaration.push_str(trimmed);
        if !trimmed.ends_with(';') {
            continue;
        }

        let pending = pending_import.take().expect("pending import checked above");
        let (method, signature) = parse_managed_declaration(&declaration, pending.kind)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        imports.push(ManagedImport {
            library: pending.library,
            symbol: pending.entrypoint.unwrap_or(method),
            signature,
            cdecl: pending.cdecl,
            source: path.to_path_buf(),
            line: pending.line,
        });
        declaration.clear();
    }

    if let Some(attribute) = pending_attribute {
        return Err(format!(
            "{} ends with an incomplete {} attribute",
            path.display(),
            attribute.kind.attribute()
        ));
    }
    if let Some(pending) = pending_import {
        return Err(format!(
            "{} ends with an incomplete {} declaration",
            path.display(),
            pending.kind.attribute()
        ));
    }
    let parsed_imports = imports.len() - initial_imports;
    if parsed_imports != expected_imports {
        return Err(format!(
            "{} contains {expected_imports} native import markers but parsed {parsed_imports}",
            path.display()
        ));
    }
    Ok(())
}

fn parse_pending_import(
    attribute: &str,
    kind: ImportKind,
    line: usize,
) -> Result<PendingImport, String> {
    let (library, entrypoint, cdecl) = parse_import_attribute(attribute, kind)?;
    Ok(PendingImport {
        kind,
        library,
        entrypoint,
        cdecl,
        line,
    })
}

fn parse_import_attribute(
    attribute: &str,
    kind: ImportKind,
) -> Result<(String, Option<String>, bool), String> {
    if ImportKind::from_attribute(attribute) != Some(kind) {
        return Err(format!(
            "malformed {} attribute: `{attribute}`",
            kind.attribute()
        ));
    }
    let arguments = attribute
        .split_once('(')
        .map(|(_, tail)| tail)
        .and_then(|tail| tail.strip_suffix(")]"))
        .ok_or_else(|| format!("malformed {} attribute: `{attribute}`", kind.attribute()))?;
    let mut parts = arguments.split(',');
    let library = parts
        .next()
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .ok_or_else(|| format!("{} has no library: `{attribute}`", kind.attribute()))?
        .to_owned();
    let mut entrypoint = None;
    let mut calling_convention = None;
    for option in parts {
        let option = option.trim();
        let Some((name, value)) = option.split_once('=') else {
            return Err(format!("malformed {} option: `{option}`", kind.attribute()));
        };
        let name = name.trim();
        let value = value.trim();
        match name {
            "EntryPoint" => {
                if entrypoint.is_some() {
                    return Err(format!(
                        "{} declares EntryPoint more than once",
                        kind.attribute()
                    ));
                }
                let symbol = value
                    .strip_prefix('"')
                    .and_then(|tail| tail.strip_suffix('"'))
                    .filter(|symbol| !symbol.is_empty())
                    .ok_or_else(|| {
                        format!("malformed {} EntryPoint: `{value}`", kind.attribute())
                    })?;
                entrypoint = Some(symbol.to_owned());
            }
            "CallingConvention" if kind == ImportKind::Dll => {
                if calling_convention.replace(value).is_some() {
                    return Err("DllImport declares CallingConvention more than once".to_owned());
                }
            }
            _ => {}
        }
    }
    let cdecl = calling_convention.is_some_and(is_cdecl_calling_convention);
    Ok((library, entrypoint, cdecl))
}

fn is_cdecl_calling_convention(value: &str) -> bool {
    let normalized = value.split_whitespace().collect::<String>();
    matches!(
        normalized.as_str(),
        "CallingConvention.Cdecl" | "System.Runtime.InteropServices.CallingConvention.Cdecl"
    )
}

fn is_declaration_trivia(source: &str) -> bool {
    source.is_empty() || source.starts_with("//") || source.starts_with('#')
}

fn parse_managed_declaration(
    declaration: &str,
    kind: ImportKind,
) -> Result<(String, AbiSignature), String> {
    let normalized = declaration.split_whitespace().collect::<Vec<_>>().join(" ");
    let open = normalized
        .find('(')
        .ok_or_else(|| format!("missing parameter list: `{normalized}`"))?;
    let close = normalized
        .rfind(')')
        .filter(|close| *close > open)
        .ok_or_else(|| format!("missing parameter-list terminator: `{normalized}`"))?;
    let prefix = normalized[..open].split_whitespace().collect::<Vec<_>>();
    if !prefix.contains(&kind.declaration_modifier()) {
        return Err(format!(
            "{} requires a {} declaration: `{normalized}`",
            kind.attribute(),
            kind.declaration_modifier()
        ));
    }
    if !prefix.contains(&"static") {
        return Err(format!(
            "{} requires a static declaration: `{normalized}`",
            kind.attribute()
        ));
    }
    if prefix.len() < 2 {
        return Err(format!(
            "unexpected native declaration prefix: `{normalized}`"
        ));
    }

    let returns = parse_managed_type(prefix[prefix.len() - 2], false);
    let method = prefix[prefix.len() - 1].to_owned();
    let params = split_managed_params(&normalized[open + 1..close])?;
    Ok((method, AbiSignature { returns, params }))
}

fn split_managed_params(params: &str) -> Result<Vec<AbiType>, String> {
    if params.trim().is_empty() {
        return Ok(Vec::new());
    }
    params
        .split(',')
        .map(|param| {
            let tokens = param.split_whitespace().collect::<Vec<_>>();
            if tokens.len() < 2 {
                return Err(format!("unexpected managed parameter `{param}`"));
            }
            let by_reference = tokens[..tokens.len() - 1]
                .iter()
                .any(|token| matches!(*token, "in" | "out" | "ref"));
            Ok(parse_managed_type(tokens[tokens.len() - 2], by_reference))
        })
        .collect()
}

fn parse_managed_type(ty: &str, by_reference: bool) -> AbiType {
    if by_reference || ty.ends_with('*') || matches!(ty, "IntPtr" | "nint") {
        return AbiType::Pointer;
    }
    match ty {
        "void" => AbiType::Void,
        "float" => AbiType::F32,
        "double" => AbiType::F64,
        "byte" => AbiType::U8,
        "ushort" => AbiType::U16,
        "uint" => AbiType::U32,
        "ulong" => AbiType::U64,
        "int" => AbiType::I32,
        "long" => AbiType::I64,
        "UIntPtr" | "nuint" => AbiType::Usize,
        other => AbiType::Named(other.to_owned()),
    }
}
