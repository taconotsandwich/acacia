use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use super::{parse_supplemental_retention, validate_generated_retention, validate_retained_parity};
use crate::managed_imports::parse_managed_imports;

#[test]
fn supplemental_parser_handles_multiline_paths_and_rejects_truncation() {
    let valid = "retain!(crate::ffi::acacia_first);\nretain!(\n crate::ffi::acacia_second\n);\n";
    let parsed = parse_supplemental_retention(valid).expect("parse valid retention source");
    assert_eq!(parsed["acacia_first"], vec![1]);
    assert_eq!(parsed["acacia_second"], vec![2]);

    let error = parse_supplemental_retention("retain!(crate::ffi::acacia_first)")
        .expect_err("missing semicolon must fail closed");
    assert!(error.contains("no semicolon"), "{error}");
}

#[test]
fn parity_validator_detects_missing_unexpected_and_duplicate_symbols() {
    let managed = BTreeSet::from(["acacia_present".to_owned()]);
    let generated = BTreeMap::from([("acacia_present".to_owned(), 1)]);
    let supplemental = BTreeMap::new();
    let direct = BTreeSet::new();
    let dynamic = BTreeSet::new();
    let mut errors = Vec::new();
    validate_retained_parity(
        &managed,
        &generated,
        &supplemental,
        &direct,
        &dynamic,
        &mut errors,
    );
    assert!(errors.is_empty(), "{errors:#?}");

    let mut empty_managed_errors = Vec::new();
    validate_retained_parity(
        &BTreeSet::new(),
        &generated,
        &supplemental,
        &direct,
        &dynamic,
        &mut empty_managed_errors,
    );
    assert!(
        empty_managed_errors
            .iter()
            .any(|error| error.contains("no managed import")),
        "{empty_managed_errors:#?}"
    );

    let missing_managed = BTreeSet::from(["acacia_missing".to_owned()]);
    let mut missing_errors = Vec::new();
    validate_retained_parity(
        &missing_managed,
        &generated,
        &supplemental,
        &direct,
        &dynamic,
        &mut missing_errors,
    );
    assert!(
        missing_errors
            .iter()
            .any(|error| error.contains("acacia_missing") && error.contains("not retained")),
        "{missing_errors:#?}"
    );

    let duplicate = BTreeMap::from([("acacia_present".to_owned(), vec![3_usize, 7_usize])]);
    let mut duplicate_errors = Vec::new();
    validate_retained_parity(
        &managed,
        &generated,
        &duplicate,
        &direct,
        &dynamic,
        &mut duplicate_errors,
    );
    assert!(
        duplicate_errors
            .iter()
            .any(|error| error.contains("acacia_present") && error.contains("2 times")),
        "{duplicate_errors:#?}"
    );
    assert!(
        duplicate_errors.iter().any(|error| {
            error.contains("acacia_present") && error.contains("generated and supplemental")
        }),
        "{duplicate_errors:#?}"
    );
}

#[test]
fn generated_retention_validator_rejects_empty_and_asymmetric_parses() {
    let mut empty_errors = Vec::new();
    validate_generated_retention(&BTreeMap::new(), &BTreeMap::new(), &mut empty_errors);
    assert!(
        empty_errors
            .iter()
            .any(|error| error.contains("found no symbols")),
        "{empty_errors:#?}"
    );

    let declarations = BTreeMap::from([("acacia_declared".to_owned(), 1)]);
    let references = BTreeMap::from([("acacia_referenced".to_owned(), 1)]);
    let mut asymmetric_errors = Vec::new();
    validate_generated_retention(&declarations, &references, &mut asymmetric_errors);
    assert!(
        asymmetric_errors
            .iter()
            .any(|error| error.contains("acacia_declared") && error.contains("unreferenced")),
        "{asymmetric_errors:#?}"
    );
    assert!(
        asymmetric_errors
            .iter()
            .any(|error| error.contains("acacia_referenced") && error.contains("undeclared")),
        "{asymmetric_errors:#?}"
    );
}

#[test]
fn managed_parser_cannot_succeed_without_parsing_every_attribute() {
    let source = r#"
        [global::System.Runtime.InteropServices.LibraryImportAttribute("acacia_ffi")]
        [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
        internal static partial uint acacia_library_implicit();
        [LibraryImport("acacia_ffi", EntryPoint = "acacia_library_explicit")]
        [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
        internal static partial void ManagedLibraryExplicit();
        [DllImport("acacia_ffi", CallingConvention = CallingConvention.Cdecl)]
        internal static extern uint acacia_dll_implicit();
        [global::System.Runtime.InteropServices.DllImportAttribute(
            "acacia_ffi",
            EntryPoint = "acacia_dll_explicit",
            CallingConvention = System.Runtime.InteropServices.CallingConvention.Cdecl)]
        internal static extern void ManagedDllExplicit();
    "#;
    let mut imports = Vec::new();
    parse_managed_imports(Path::new("fixture.cs"), source, &mut imports)
        .expect("parse complete fixture");
    assert_eq!(
        imports
            .iter()
            .map(|import| import.symbol.as_str())
            .collect::<Vec<_>>(),
        [
            "acacia_library_implicit",
            "acacia_library_explicit",
            "acacia_dll_implicit",
            "acacia_dll_explicit",
        ]
    );
    assert!(imports.iter().all(|import| import.cdecl));

    let no_convention =
        "[DllImport(\"acacia_ffi\")]\ninternal static extern void acacia_default_call();\n";
    let mut default_call = Vec::new();
    parse_managed_imports(Path::new("fixture.cs"), no_convention, &mut default_call)
        .expect("parse DllImport with its default calling convention");
    assert!(!default_call[0].cdecl);

    for truncated in [
        "[LibraryImport(\"acacia_ffi\")]\n",
        "[DllImport(\"acacia_ffi\")]\n",
        "[LibraryImport(\"acacia_ffi\")]\ninternal static extern void acacia_wrong();\n",
        "[DllImport(\"acacia_ffi\")]\ninternal static partial void acacia_wrong();\n",
    ] {
        let error = parse_managed_imports(Path::new("fixture.cs"), truncated, &mut Vec::new())
            .expect_err("unpaired or mismatched declaration must fail closed");
        assert!(
            error.contains("incomplete") || error.contains("requires"),
            "{error}"
        );
    }

    let rebound = r#"
        [LibraryImport("acacia_ffi")]
        internal static extern void acacia_wrong();
        internal static partial void acacia_unrelated();
    "#;
    let error = parse_managed_imports(Path::new("fixture.cs"), rebound, &mut Vec::new())
        .expect_err("attribute must bind to the first declaration");
    assert!(
        error.contains("LibraryImport requires a partial declaration"),
        "{error}"
    );

    let non_static = "[DllImport(\"acacia_ffi\")]\ninternal extern void acacia_non_static();\n";
    let error = parse_managed_imports(Path::new("fixture.cs"), non_static, &mut Vec::new())
        .expect_err("native imports must be static");
    assert!(
        error.contains("DllImport requires a static declaration"),
        "{error}"
    );

    let malformed = "[DllImport(\"acacia_ffi\", CallingConvention)]\n";
    let error = parse_managed_imports(Path::new("fixture.cs"), malformed, &mut Vec::new())
        .expect_err("malformed DllImport option must fail closed");
    assert!(error.contains("malformed DllImport option"), "{error}");
}
