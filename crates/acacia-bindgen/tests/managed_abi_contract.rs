use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use acacia_bindgen::{ApiModel, FunctionDesc};

#[path = "managed_abi_contract/export_inventory.rs"]
mod export_inventory;

#[derive(Clone, Debug, Eq, PartialEq)]
enum AbiType {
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
struct AbiSignature {
    returns: AbiType,
    params: Vec<AbiType>,
}

#[derive(Clone, Debug)]
struct ManagedImport {
    library: String,
    symbol: String,
    signature: AbiSignature,
    cdecl: bool,
    source: PathBuf,
    line: usize,
}

#[test]
fn checked_in_managed_abi_matches_descriptors_and_retained_exports() {
    let contract = ContractFixture::load();
    let errors = validate_contract(
        &contract.model,
        &contract.c_prototypes,
        &contract.retention_declarations,
        &contract.retention_references,
        &contract.managed_imports,
    );
    let mut errors = errors;
    errors.extend(export_inventory::validate_managed_export_inventory(
        &workspace_root(),
        &contract.retention_declarations,
        &contract.retention_references,
        &contract.managed_imports,
    ));

    assert!(
        errors.is_empty(),
        "checked-in ABI artifacts disagree:\n{}",
        errors.join("\n")
    );
}

#[test]
fn signature_validator_rejects_same_width_calling_convention_drift() {
    let mut contract = ContractFixture::load();
    let target = "acacia_time_get_elapsed";
    let imports = contract
        .managed_imports
        .iter_mut()
        .filter(|import| import.symbol == target)
        .collect::<Vec<_>>();
    assert!(!imports.is_empty(), "negative-control import must exist");
    for import in imports {
        import.signature.returns = AbiType::U64;
    }

    let errors = validate_contract(
        &contract.model,
        &contract.c_prototypes,
        &contract.retention_declarations,
        &contract.retention_references,
        &contract.managed_imports,
    );

    assert!(
        errors.iter().any(|error| {
            error.contains(target)
                && error.contains("managed signature")
                && error.contains("F64")
                && error.contains("U64")
        }),
        "same-width floating-point/integer drift was not detected: {errors:#?}"
    );
}

struct ContractFixture {
    model: ApiModel,
    c_prototypes: BTreeMap<String, Vec<String>>,
    retention_declarations: BTreeMap<String, usize>,
    retention_references: BTreeMap<String, usize>,
    managed_imports: Vec<ManagedImport>,
}

impl ContractFixture {
    fn load() -> Self {
        let root = workspace_root();
        let api_dir = root.join("crates/acacia-bindgen/api");
        let model = ApiModel::load_dir(&api_dir).expect("load checked-in API descriptors");
        assert!(
            !model.functions.is_empty(),
            "ABI descriptor manifest must not be empty"
        );

        let header =
            fs::read_to_string(root.join("bindings/output/acacia.h")).expect("read C ABI header");
        let retention = fs::read_to_string(root.join("bindings/output/ffi_retain.rs"))
            .expect("read Rust retention output");
        let managed_imports =
            collect_managed_imports(&root.join("dotnet/Acacia")).unwrap_or_else(|error| {
                panic!("read managed native imports: {error}");
            });

        Self {
            model,
            c_prototypes: parse_c_prototypes(&header),
            retention_declarations: parse_retention_symbols(&retention, "fn "),
            retention_references: parse_retention_symbols(&retention, "black_box("),
            managed_imports,
        }
    }
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("acacia-bindgen must live under crates/")
        .to_path_buf()
}

fn validate_contract(
    model: &ApiModel,
    c_prototypes: &BTreeMap<String, Vec<String>>,
    retention_declarations: &BTreeMap<String, usize>,
    retention_references: &BTreeMap<String, usize>,
    managed_imports: &[ManagedImport],
) -> Vec<String> {
    let mut errors = Vec::new();
    let expected_symbols = model
        .functions
        .iter()
        .map(|function| function.name.as_str())
        .collect::<BTreeSet<_>>();

    validate_symbol_inventory(
        "C header",
        &expected_symbols,
        &c_prototypes
            .iter()
            .map(|(name, values)| (name.as_str(), values.len()))
            .collect(),
        &mut errors,
    );
    validate_symbol_inventory(
        "Rust retention declaration",
        &expected_symbols,
        &retention_declarations
            .iter()
            .map(|(name, count)| (name.as_str(), *count))
            .collect(),
        &mut errors,
    );
    validate_symbol_inventory(
        "Rust retention reference",
        &expected_symbols,
        &retention_references
            .iter()
            .map(|(name, count)| (name.as_str(), *count))
            .collect(),
        &mut errors,
    );

    let generated_managed = managed_imports
        .iter()
        .filter(|import| {
            import
                .source
                .file_name()
                .is_some_and(|name| name == "NativeMethods.g.cs")
        })
        .fold(BTreeMap::<&str, usize>::new(), |mut counts, import| {
            *counts.entry(import.symbol.as_str()).or_default() += 1;
            counts
        });
    let expected_generated = model
        .functions
        .iter()
        .filter(|function| !function.skip_csharp)
        .map(|function| function.name.as_str())
        .collect::<BTreeSet<_>>();
    validate_symbol_inventory(
        "generated managed import",
        &expected_generated,
        &generated_managed,
        &mut errors,
    );

    for function in &model.functions {
        validate_c_prototype(function, c_prototypes, &mut errors);
        validate_managed_import(function, model, managed_imports, &mut errors);
    }

    errors
}

fn validate_symbol_inventory(
    label: &str,
    expected: &BTreeSet<&str>,
    actual: &BTreeMap<&str, usize>,
    errors: &mut Vec<String>,
) {
    for symbol in expected {
        match actual.get(symbol) {
            None => errors.push(format!("{label} is missing {symbol}")),
            Some(1) => {}
            Some(count) => errors.push(format!("{label} contains {symbol} {count} times")),
        }
    }
    for symbol in actual.keys() {
        if !expected.contains(symbol) {
            errors.push(format!("{label} contains unexpected symbol {symbol}"));
        }
    }
}

fn validate_c_prototype(
    function: &FunctionDesc,
    prototypes: &BTreeMap<String, Vec<String>>,
    errors: &mut Vec<String>,
) {
    let Some(actual) = prototypes.get(&function.name) else {
        return;
    };
    if actual.len() != 1 {
        return;
    }
    let expected = expected_c_prototype(function);
    if actual[0] != expected {
        errors.push(format!(
            "{} C signature differs: expected `{expected}`, found `{}`",
            function.name, actual[0]
        ));
    }
}

fn validate_managed_import(
    function: &FunctionDesc,
    model: &ApiModel,
    imports: &[ManagedImport],
    errors: &mut Vec<String>,
) {
    let candidates = imports
        .iter()
        .filter(|import| import.symbol == function.name)
        .collect::<Vec<_>>();
    if candidates.is_empty() {
        errors.push(format!(
            "managed native-import surface is missing {}",
            function.name
        ));
        return;
    }

    let expected = expected_managed_signature(function, model);
    for import in candidates {
        if import.signature != expected {
            errors.push(format!(
                "{} managed signature in {} differs: expected {expected:?}, found {:?}",
                function.name,
                import.source.display(),
                import.signature
            ));
        }
        if !import.cdecl {
            errors.push(format!(
                "{} managed import in {} does not declare CallConvCdecl",
                function.name,
                import.source.display()
            ));
        }
    }
}

fn expected_c_prototype(function: &FunctionDesc) -> String {
    let params = if function.params.is_empty() {
        "void".to_owned()
    } else {
        function
            .params
            .iter()
            .map(|param| format!("{} {}", c_type(&param.ty), param.name))
            .collect::<Vec<_>>()
            .join(", ")
    };
    format!("{} {}({params});", c_type(&function.returns), function.name)
}

fn c_type(ty: &str) -> String {
    if acacia_bindgen::parse_asset_ref(ty).is_some() {
        return "acacia_asset_ref_t".to_owned();
    }
    if let Some(inner) = ty.strip_prefix("*const *const ") {
        return format!("const {}* const*", c_type(inner));
    }
    if let Some(inner) = ty.strip_prefix("*const ") {
        return format!("const {}*", c_type(inner));
    }
    if let Some(inner) = ty.strip_prefix("*mut ") {
        return format!("{}*", c_type(inner));
    }
    match ty {
        "f32" => "float".to_owned(),
        "f64" => "double".to_owned(),
        "u8" => "uint8_t".to_owned(),
        "u16" => "uint16_t".to_owned(),
        "u32" => "uint32_t".to_owned(),
        "u64" => "uint64_t".to_owned(),
        "i32" => "int32_t".to_owned(),
        "i64" => "int64_t".to_owned(),
        "usize" => "size_t".to_owned(),
        "bool" => "uint8_t".to_owned(),
        "void" => "void".to_owned(),
        other => format!("acacia_{}", snake_case(other)),
    }
}

fn snake_case(value: &str) -> String {
    let mut output = String::new();
    for (index, character) in value.chars().enumerate() {
        if index > 0 && character.is_uppercase() {
            output.push('_');
        }
        output.extend(character.to_lowercase());
    }
    output
}

fn expected_managed_signature(function: &FunctionDesc, model: &ApiModel) -> AbiSignature {
    AbiSignature {
        returns: expected_managed_type(&function.returns, model),
        params: function
            .params
            .iter()
            .map(|param| expected_managed_type(&param.ty, model))
            .collect(),
    }
}

fn expected_managed_type(ty: &str, model: &ApiModel) -> AbiType {
    if ty.starts_with("*const ") || ty.starts_with("*mut ") {
        return AbiType::Pointer;
    }
    if acacia_bindgen::parse_asset_ref(ty).is_some() {
        return AbiType::Named("FfiAssetRef".to_owned());
    }
    match ty {
        "void" => AbiType::Void,
        "f32" => AbiType::F32,
        "f64" => AbiType::F64,
        "u8" | "bool" => AbiType::U8,
        "u16" => AbiType::U16,
        "u32" => AbiType::U32,
        "u64" => AbiType::U64,
        "i32" => AbiType::I32,
        "i64" => AbiType::I64,
        "usize" => AbiType::Usize,
        other => {
            let managed_name = model
                .types
                .iter()
                .find(|candidate| candidate.name == other)
                .filter(|candidate| !candidate.csharp_name.is_empty())
                .map_or(other, |candidate| candidate.csharp_name.as_str());
            AbiType::Named(managed_name.to_owned())
        }
    }
}

fn parse_c_prototypes(source: &str) -> BTreeMap<String, Vec<String>> {
    let mut prototypes = BTreeMap::<String, Vec<String>>::new();
    for line in source.lines().map(str::trim) {
        if !line.ends_with(");") {
            continue;
        }
        let Some(open) = line.find('(') else {
            continue;
        };
        let Some(name) = line[..open].split_whitespace().last() else {
            continue;
        };
        if !name.starts_with("acacia_") {
            continue;
        }
        prototypes
            .entry(name.to_owned())
            .or_default()
            .push(line.to_owned());
    }
    prototypes
}

fn parse_retention_symbols(source: &str, marker: &str) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    for line in source.lines().map(str::trim) {
        let Some(start) = line.find(marker).map(|index| index + marker.len()) else {
            continue;
        };
        let tail = &line[start..];
        let symbol = tail
            .chars()
            .take_while(|character| character.is_ascii_alphanumeric() || *character == '_')
            .collect::<String>();
        if symbol.starts_with("acacia_") {
            *counts.entry(symbol).or_default() += 1;
        }
    }
    counts
}

fn collect_managed_imports(root: &Path) -> Result<Vec<ManagedImport>, String> {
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

fn parse_managed_imports(
    path: &Path,
    source: &str,
    imports: &mut Vec<ManagedImport>,
) -> Result<(), String> {
    let expected_imports = source.matches("[LibraryImport").count();
    let initial_imports = imports.len();
    let mut pending_import: Option<(String, Option<String>, usize)> = None;
    let mut pending_cdecl = false;
    let mut declaration = String::new();

    for (line_index, line) in source.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with("[LibraryImport(") {
            if pending_import.is_some() {
                return Err(format!(
                    "{} contains adjacent LibraryImport attributes without a declaration",
                    path.display()
                ));
            }
            let (library, entrypoint) = parse_library_import_attribute(trimmed)
                .map_err(|error| format!("{}:{}: {error}", path.display(), line_index + 1))?;
            pending_import = Some((library, entrypoint, line_index + 1));
            pending_cdecl = false;
            declaration.clear();
            continue;
        }
        if pending_import.is_none() {
            continue;
        }
        if trimmed.contains("CallConvCdecl") {
            pending_cdecl = true;
            continue;
        }
        if declaration.is_empty() && !trimmed.contains(" partial ") {
            continue;
        }

        if !declaration.is_empty() {
            declaration.push(' ');
        }
        declaration.push_str(trimmed);
        if !trimmed.ends_with(';') {
            continue;
        }

        let (library, entrypoint, line) =
            pending_import.take().expect("pending import checked above");
        let (method, signature) = parse_managed_declaration(&declaration)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        imports.push(ManagedImport {
            library,
            symbol: entrypoint.unwrap_or(method),
            signature,
            cdecl: pending_cdecl,
            source: path.to_path_buf(),
            line,
        });
        declaration.clear();
    }

    if pending_import.is_some() {
        return Err(format!(
            "{} ends with an incomplete LibraryImport declaration",
            path.display()
        ));
    }
    let parsed_imports = imports.len() - initial_imports;
    if parsed_imports != expected_imports {
        return Err(format!(
            "{} contains {expected_imports} LibraryImport markers but parsed {parsed_imports}",
            path.display()
        ));
    }
    Ok(())
}

fn parse_library_import_attribute(attribute: &str) -> Result<(String, Option<String>), String> {
    let arguments = attribute
        .strip_prefix("[LibraryImport(")
        .and_then(|tail| tail.strip_suffix(")]"))
        .ok_or_else(|| format!("malformed LibraryImport attribute: `{attribute}`"))?;
    let mut parts = arguments.split(',');
    let library = parts
        .next()
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .ok_or_else(|| format!("LibraryImport has no library: `{attribute}`"))?
        .to_owned();
    let mut entrypoint = None;
    for option in parts {
        let option = option.trim();
        let Some((name, value)) = option.split_once('=') else {
            return Err(format!("malformed LibraryImport option: `{option}`"));
        };
        if name.trim() != "EntryPoint" {
            continue;
        }
        if entrypoint.is_some() {
            return Err("LibraryImport declares EntryPoint more than once".to_owned());
        }
        let value = value.trim();
        let symbol = value
            .strip_prefix('"')
            .and_then(|tail| tail.strip_suffix('"'))
            .filter(|symbol| !symbol.is_empty())
            .ok_or_else(|| format!("malformed LibraryImport EntryPoint: `{value}`"))?;
        entrypoint = Some(symbol.to_owned());
    }
    Ok((library, entrypoint))
}

fn parse_managed_declaration(declaration: &str) -> Result<(String, AbiSignature), String> {
    let normalized = declaration.split_whitespace().collect::<Vec<_>>().join(" ");
    let marker = " partial ";
    let tail = normalized
        .split_once(marker)
        .map(|(_, tail)| tail)
        .ok_or_else(|| format!("not a partial native declaration: `{normalized}`"))?;
    let open = tail
        .find('(')
        .ok_or_else(|| format!("missing parameter list: `{normalized}`"))?;
    let close = tail
        .rfind(')')
        .ok_or_else(|| format!("missing parameter-list terminator: `{normalized}`"))?;
    let prefix = tail[..open].split_whitespace().collect::<Vec<_>>();
    if prefix.len() != 2 {
        return Err(format!(
            "unexpected native declaration prefix: `{normalized}`"
        ));
    }

    let returns = parse_managed_type(prefix[0], false);
    let method = prefix[1].to_owned();
    let params = split_managed_params(&tail[open + 1..close])?;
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
