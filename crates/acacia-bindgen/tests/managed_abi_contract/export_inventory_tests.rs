use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use super::{parse_supplemental_retention, validate_generated_retention, validate_retained_parity};
use crate::parse_managed_imports;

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
        [LibraryImport("acacia_ffi")]
        [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
        internal static partial uint acacia_first();
        [LibraryImport("acacia_ffi", EntryPoint = "acacia_second")]
        internal static partial void ManagedSecond();
    "#;
    let mut imports = Vec::new();
    parse_managed_imports(Path::new("fixture.cs"), source, &mut imports)
        .expect("parse complete fixture");
    assert_eq!(imports.len(), 2);
    assert_eq!(imports[0].symbol, "acacia_first");
    assert_eq!(imports[1].symbol, "acacia_second");

    let truncated = "[LibraryImport(\"acacia_ffi\")]\n";
    let error = parse_managed_imports(Path::new("fixture.cs"), truncated, &mut Vec::new())
        .expect_err("unpaired attribute must fail closed");
    assert!(error.contains("incomplete"), "{error}");
}
