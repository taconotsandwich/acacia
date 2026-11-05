use std::fs;
use std::path::{Path, PathBuf};

#[path = "csharp_source.rs"]
mod csharp_source;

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
    /// An unmanaged Cdecl function pointer with this signature.
    FnPointer(Box<AbiSignature>),
    Named(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct AbiSignature {
    pub(crate) returns: AbiType,
    pub(crate) params: Vec<AbiType>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ManagedSlot {
    pub(crate) ty: String,
    pub(crate) by_reference: bool,
    pub(crate) marshal_as: Option<String>,
}

impl ManagedSlot {
    fn abi_type(&self) -> AbiType {
        parse_managed_type(&self.ty, self.by_reference)
    }
}

#[derive(Clone, Debug)]
pub(crate) struct ManagedImport {
    pub(crate) library: String,
    pub(crate) symbol: String,
    pub(crate) signature: AbiSignature,
    pub(crate) cdecl: bool,
    pub(crate) source: PathBuf,
    pub(crate) line: usize,
    pub(crate) string_marshalling: Option<String>,
    pub(crate) returns: ManagedSlot,
    pub(crate) params: Vec<ManagedSlot>,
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
    string_marshalling: Option<String>,
    return_marshal_as: Option<String>,
}

struct PendingAttribute {
    kind: ImportKind,
    source: String,
    line: usize,
}

pub(crate) fn collect_managed_imports(root: &Path) -> Result<Vec<ManagedImport>, String> {
    let mut imports = Vec::new();
    for path in csharp_paths(root)? {
        let source = fs::read_to_string(&path).map_err(|error| error.to_string())?;
        parse_managed_imports(&path, &source, &mut imports)?;
    }
    Ok(imports)
}

pub(crate) fn csharp_paths(root: &Path) -> Result<Vec<PathBuf>, String> {
    let mut paths = Vec::new();
    collect_csharp_paths(root, &mut paths).map_err(|error| error.to_string())?;
    paths.sort();
    Ok(paths)
}

pub(super) fn collect_csharp_paths(root: &Path, paths: &mut Vec<PathBuf>) -> std::io::Result<()> {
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
    let source = csharp_source::SourceViews::new(source)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    let expected_imports = ImportKind::ALL
        .iter()
        .map(|kind| kind.marker_count(&source.code))
        .sum::<usize>();
    let initial_imports = imports.len();
    let mut pending_import: Option<PendingImport> = None;
    let mut pending_attribute: Option<PendingAttribute> = None;
    let mut declaration_attribute = false;
    let mut declaration = String::new();

    for (line_index, (line, code)) in source
        .without_comments
        .lines()
        .zip(source.code.lines())
        .enumerate()
    {
        let trimmed = line.trim();
        let code = code.trim();
        if let Some(attribute) = pending_attribute.as_mut() {
            attribute.source.push(' ');
            attribute.source.push_str(trimmed);
            if !code.ends_with(")]") {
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
        if let Some(kind) = ImportKind::from_attribute(code) {
            if pending_import.is_some() {
                return Err(format!(
                    "{} contains adjacent native import attributes without a declaration",
                    path.display()
                ));
            }
            if !code.ends_with(")]") {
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
            if declaration_attribute || code.starts_with('[') {
                if pending.kind == ImportKind::Library && code.contains("CallConvCdecl") {
                    pending.cdecl = true;
                }
                if code.contains("MarshalAs") {
                    let value = parse_return_marshal_as(trimmed).map_err(|error| {
                        format!("{}:{}: {error}", path.display(), line_index + 1)
                    })?;
                    if pending.return_marshal_as.replace(value).is_some() {
                        return Err(format!(
                            "{}:{}: declares [return: MarshalAs] more than once",
                            path.display(),
                            line_index + 1
                        ));
                    }
                }
                declaration_attribute = !code.ends_with(']');
                continue;
            }
            if is_declaration_trivia(code) {
                continue;
            }
        }

        if !declaration.is_empty() {
            declaration.push(' ');
        }
        declaration.push_str(trimmed);
        if !code.ends_with(';') {
            continue;
        }

        let pending = pending_import.take().expect("pending import checked above");
        let (method, returns, params) =
            parse_managed_declaration(&declaration, pending.kind, pending.return_marshal_as)
                .map_err(|error| format!("{}: {error}", path.display()))?;
        imports.push(ManagedImport {
            library: pending.library,
            symbol: pending.entrypoint.unwrap_or(method),
            signature: AbiSignature {
                returns: returns.abi_type(),
                params: params.iter().map(ManagedSlot::abi_type).collect(),
            },
            cdecl: pending.cdecl,
            source: path.to_path_buf(),
            line: pending.line,
            string_marshalling: pending.string_marshalling,
            returns,
            params,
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
    let mut string_marshalling = None;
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
            "StringMarshalling" if kind == ImportKind::Library => {
                if string_marshalling.replace(value.to_owned()).is_some() {
                    return Err(
                        "LibraryImport declares StringMarshalling more than once".to_owned()
                    );
                }
            }
            _ => {
                return Err(format!(
                    "{} declares unmodelled option `{name}`",
                    kind.attribute()
                ));
            }
        }
    }
    Ok(PendingImport {
        kind,
        library,
        entrypoint,
        cdecl: calling_convention.is_some_and(is_cdecl_calling_convention),
        line,
        string_marshalling,
        return_marshal_as: None,
    })
}

fn parse_return_marshal_as(attribute: &str) -> Result<String, String> {
    attribute
        .strip_prefix("[return:")
        .map(str::trim_start)
        .and_then(|tail| tail.strip_prefix("MarshalAs("))
        .and_then(|tail| tail.strip_suffix(")]"))
        .map(str::to_owned)
        .ok_or_else(|| format!("unmodelled marshalling attribute `{attribute}`"))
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
    return_marshal_as: Option<String>,
) -> Result<(String, ManagedSlot, Vec<ManagedSlot>), String> {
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

    let returns = ManagedSlot {
        ty: prefix[prefix.len() - 2].to_owned(),
        by_reference: false,
        marshal_as: return_marshal_as,
    };
    let method = prefix[prefix.len() - 1].to_owned();
    let params = split_managed_params(&normalized[open + 1..close])?;
    Ok((method, returns, params))
}

/// Splits a parameter list at the commas that separate parameters, not those
/// inside a function pointer type's `<...>`.
fn split_managed_params(params: &str) -> Result<Vec<ManagedSlot>, String> {
    if params.trim().is_empty() {
        return Ok(Vec::new());
    }
    let mut slots = Vec::new();
    let mut depth = 0_usize;
    let mut start = 0;
    for (index, character) in params.char_indices() {
        match character {
            '<' => depth += 1,
            '>' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                slots.push(parse_managed_slot(&params[start..index])?);
                start = index + 1;
            }
            _ => {}
        }
    }
    slots.push(parse_managed_slot(&params[start..])?);
    Ok(slots)
}

/// Splits a parameter into its modifiers and its type, dropping its name. A
/// function pointer type holds spaces: `delegate* unmanaged[Cdecl]<ulong, int, byte> panel`.
fn split_managed_slot(param: &str) -> Option<(&str, &str)> {
    let (head, _name) = param.trim().rsplit_once(' ')?;
    if let Some(start) = head.find("delegate*") {
        return Some(head.split_at(start));
    }
    Some(head.rsplit_once(' ').unwrap_or(("", head)))
}

/// The calling convention and the parameter then return types of a function
/// pointer type such as `delegate* unmanaged[Cdecl]<ulong, int, byte>`.
pub(crate) fn split_function_pointer(ty: &str) -> Option<(&str, Vec<&str>)> {
    let (convention, types) = ty
        .strip_prefix("delegate* ")?
        .strip_suffix('>')?
        .split_once('<')?;
    Some((convention, types.split(',').map(str::trim).collect()))
}

fn parse_managed_slot(param: &str) -> Result<ManagedSlot, String> {
    let (modifiers, ty) = split_managed_slot(param)
        .ok_or_else(|| format!("unexpected managed parameter `{param}`"))?;
    let mut by_reference = false;
    let mut marshal_as = None;
    for token in modifiers.split_whitespace() {
        match token {
            "in" | "out" | "ref" => by_reference = true,
            _ if token.starts_with('[') => {
                let value = token
                    .strip_prefix("[MarshalAs(")
                    .and_then(|tail| tail.strip_suffix(")]"))
                    .ok_or_else(|| format!("unmodelled parameter attribute `{token}`"))?;
                if marshal_as.replace(value.to_owned()).is_some() {
                    return Err(format!("parameter declares MarshalAs twice: `{param}`"));
                }
            }
            _ => return Err(format!("unmodelled parameter modifier `{token}`")),
        }
    }
    Ok(ManagedSlot {
        ty: ty.to_owned(),
        by_reference,
        marshal_as,
    })
}

fn parse_managed_type(ty: &str, by_reference: bool) -> AbiType {
    if by_reference || ty.ends_with('*') || matches!(ty, "IntPtr" | "nint") {
        return AbiType::Pointer;
    }
    if let Some(("unmanaged[Cdecl]", types)) = split_function_pointer(ty)
        && let Some((returns, params)) = types.split_last()
    {
        return AbiType::FnPointer(Box::new(AbiSignature {
            returns: parse_managed_type(returns, false),
            params: params
                .iter()
                .map(|param| parse_managed_type(param, false))
                .collect(),
        }));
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
