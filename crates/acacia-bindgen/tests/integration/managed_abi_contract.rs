use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;

use acacia_bindgen::{ApiModel, FunctionDesc};

mod export_inventory;
mod managed_imports;
mod marshalling;
mod package_ffi_retention;

use managed_imports::{AbiSignature, AbiType, ManagedImport, collect_managed_imports};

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
    errors.extend(marshalling::validate_import_marshalling(
        &workspace_root(),
        &contract.managed_imports,
        &contract.blittable_types,
    ));
    errors.extend(marshalling::validate_runtime_marshalling_disabled(&workspace_root()));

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
    blittable_types: BTreeSet<String>,
}

impl ContractFixture {
    fn load() -> Self {
        let root = workspace_root();
        let model = ApiModel::load_workspace(&root).expect("load checked-in API descriptors");
        assert!(!model.functions.is_empty(), "ABI descriptor manifest must not be empty");

        let header = fs::read_to_string(root.join("bindings/output/acacia.h")).expect("read C ABI header");
        let retention =
            fs::read_to_string(root.join("bindings/output/ffi_retain.rs")).expect("read Rust retention output");
        let managed_root = root.join("dotnet/Acacia");
        let managed_imports = collect_managed_imports(&managed_root).unwrap_or_else(|error| {
            panic!("read managed native imports: {error}");
        });
        let blittable_types = marshalling::collect_blittable_types(&managed_root)
            .unwrap_or_else(|error| panic!("read managed blittable types: {error}"));

        Self {
            model,
            c_prototypes: parse_c_prototypes(&header),
            retention_declarations: parse_retention_symbols(&retention, "fn "),
            retention_references: parse_retention_symbols(&retention, "black_box("),
            managed_imports,
            blittable_types,
        }
    }
}

fn workspace_root() -> PathBuf {
    acacia_bindgen::api_sources::workspace_root()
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
        .filter(|function| function.targets.includes_native())
        .map(FunctionDesc::symbol)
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
        .fold(BTreeMap::<String, usize>::new(), |mut counts, import| {
            *counts
                .entry(format!("{}|{}", import.library, import.symbol))
                .or_default() += 1;
            counts
        });
    let expected_generated_owned = model
        .functions
        .iter()
        .filter(|function| !function.skip_csharp)
        .map(|function| format!("{}|{}", managed_library_expr(function), function.symbol()))
        .collect::<BTreeSet<_>>();
    let expected_generated = expected_generated_owned
        .iter()
        .map(String::as_str)
        .collect::<BTreeSet<_>>();
    let generated_managed_refs = generated_managed
        .iter()
        .map(|(key, count)| (key.as_str(), *count))
        .collect::<BTreeMap<_, _>>();
    validate_symbol_inventory(
        "generated managed import",
        &expected_generated,
        &generated_managed_refs,
        &mut errors,
    );

    for function in &model.functions {
        validate_c_prototype(function, model, c_prototypes, &mut errors);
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

fn managed_library_expr(function: &FunctionDesc) -> &'static str {
    match function.library.trim() {
        "" | "bindgen" => "BindgenLibName",
        "acacia_ffi" => "\"acacia_ffi\"",
        "acacia_net" => "NetLibName",
        "acacia_net_world" => "WorldNetLibName",
        "acacia_http_server" => "HttpServerLibName",
        "acacia_web_bridge" => "\"acacia_web_bridge\"",
        other => panic!("unexpected library `{other}` on {}", function.name),
    }
}

fn validate_c_prototype(
    function: &FunctionDesc,
    model: &ApiModel,
    prototypes: &BTreeMap<String, Vec<String>>,
    errors: &mut Vec<String>,
) {
    if !function.targets.includes_native() || !function.entry_point.is_empty() {
        return;
    }
    let Some(actual) = prototypes.get(&function.name) else {
        return;
    };
    if actual.len() != 1 {
        return;
    }
    let expected = expected_c_prototype(function, model);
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
    if function.skip_csharp {
        return;
    }
    let library_expr = managed_library_expr(function);
    let symbol = function.symbol();
    let candidates = imports
        .iter()
        .filter(|import| import.symbol == symbol && import.library == library_expr)
        .collect::<Vec<_>>();
    if candidates.is_empty() {
        errors.push(format!("managed native-import surface is missing {}", function.name));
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
                "{} managed import in {} does not declare the C calling convention",
                function.name,
                import.source.display()
            ));
        }
    }
}

fn expected_c_prototype(function: &FunctionDesc, model: &ApiModel) -> String {
    let params = if function.params.is_empty() {
        "void".to_owned()
    } else {
        function
            .params
            .iter()
            .map(|p| c_declaration(&c_type(&p.ty, model), &p.name))
            .collect::<Vec<_>>()
            .join(", ")
    };
    format!("{} {}({params});", c_type(&function.returns, model), function.name)
}

/// Names a parameter; a function pointer names it inside: `uint8_t (*panel)(uint64_t)`.
fn c_declaration(ty: &str, name: &str) -> String {
    match ty.split_once("(*)") {
        Some((returns, params)) => format!("{returns}(*{name}){params}"),
        None => format!("{ty} {name}"),
    }
}

fn c_type(ty: &str, model: &ApiModel) -> String {
    if acacia_bindgen::parse_asset_ref(ty).is_some() {
        return "acacia_asset_ref_t".to_owned();
    }
    if let Some(fn_pointer) = acacia_bindgen::parse_fn_pointer(ty) {
        let params = fn_pointer.params.iter().map(|param| c_type(param, model));
        return format!(
            "{} (*)({})",
            c_type(fn_pointer.returns, model),
            params.collect::<Vec<_>>().join(", ")
        );
    }
    if let Some(inner) = ty.strip_prefix("*const *const ") {
        return format!("const {}* const*", c_type(inner, model));
    }
    if let Some(inner) = ty.strip_prefix("*const ") {
        return format!("const {}*", c_type(inner, model));
    }
    if let Some(inner) = ty.strip_prefix("*mut ") {
        return format!("{}*", c_type(inner, model));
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
        other => {
            let name = format!("acacia_{}", snake_case(other));
            if model.functions.iter().any(|function| function.name == name) {
                format!("{name}_t")
            } else {
                name
            }
        }
    }
}

fn snake_case(value: &str) -> String {
    let mut output = String::new();
    let mut chars = value.chars().peekable();
    let mut prev: Option<char> = None;
    while let Some(character) = chars.next() {
        let next = chars.peek().copied();
        if character.is_uppercase()
            && let Some(prev_ch) = prev
            && (!prev_ch.is_uppercase() || next.is_some_and(char::is_lowercase))
        {
            output.push('_');
        }
        output.extend(character.to_lowercase());
        prev = Some(character);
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
    if let Some(fn_pointer) = acacia_bindgen::parse_fn_pointer(ty) {
        return AbiType::FnPointer(Box::new(AbiSignature {
            returns: expected_managed_type(fn_pointer.returns, model),
            params: fn_pointer
                .params
                .iter()
                .map(|param| expected_managed_type(param, model))
                .collect(),
        }));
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
        prototypes.entry(name.to_owned()).or_default().push(line.to_owned());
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
