use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use super::{named_test_exports, validate_generated_retention, validate_retained_parity};
use crate::managed_abi_contract::managed_imports::parse_managed_imports;

#[test]
fn a_test_export_needs_a_managed_test_that_names_it() {
    let supplemental = BTreeMap::from([
        ("acacia_test_named".to_owned(), vec![1_usize]),
        ("acacia_test_named_longer".to_owned(), vec![2_usize]),
        ("acacia_shipping".to_owned(), vec![3_usize]),
    ]);
    let sources = [r#"Resolve("acacia_test_named"); Resolve("acacia_shipping");"#.to_owned()];
    let named = named_test_exports(&supplemental, &sources);
    assert_eq!(named, BTreeSet::from(["acacia_test_named".to_owned()]));

    let mut errors = Vec::new();
    validate_retained_parity(
        &BTreeSet::new(),
        &BTreeMap::new(),
        &supplemental,
        &BTreeSet::new(),
        &named,
        &mut errors,
    );
    let flagged = |symbol: &str| {
        errors
            .iter()
            .any(|error| error.contains(&format!("export {symbol} has no managed import")))
    };
    assert!(!flagged("acacia_test_named"), "{errors:#?}");
    assert!(flagged("acacia_test_named_longer"), "{errors:#?}");
    // Being named is not enough for an export a shipping build relies on.
    assert!(flagged("acacia_shipping"), "{errors:#?}");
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
            error.contains("acacia_present")
                && error.contains("retained from 2 sources: generated, supplemental")
        }),
        "{duplicate_errors:#?}"
    );
}

#[test]
fn parity_validator_reports_one_duplicate_source_error_per_symbol() {
    let managed = BTreeSet::from(["acacia_shared".to_owned(), "acacia_single".to_owned()]);
    let generated = BTreeMap::from([
        ("acacia_shared".to_owned(), 1),
        ("acacia_single".to_owned(), 1),
    ]);
    let supplemental = BTreeMap::from([("acacia_shared".to_owned(), vec![12_usize])]);
    let direct = BTreeSet::from(["acacia_shared".to_owned()]);
    let mut errors = Vec::new();
    validate_retained_parity(
        &managed,
        &generated,
        &supplemental,
        &direct,
        &BTreeSet::new(),
        &mut errors,
    );

    let duplicates = errors
        .iter()
        .filter(|error| error.contains("retained from"))
        .collect::<Vec<_>>();
    assert_eq!(
        duplicates.len(),
        1,
        "one symbol retained from every source is one fault, not one per pair: {errors:#?}"
    );
    assert_eq!(
        duplicates[0],
        &"retention symbol acacia_shared is retained from 3 sources: generated, supplemental, direct"
            .to_owned(),
        "{errors:#?}"
    );
    assert!(
        !errors.iter().any(|error| error.contains("acacia_single")),
        "a symbol with one source is not a duplicate: {errors:#?}"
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

#[test]
fn managed_parser_ignores_imports_in_comments_and_literal_text() {
    let real_import = r#"[DllImport("acacia_ffi", EntryPoint = "acacia_real", CallingConvention = CallingConvention.Cdecl)]
internal static extern uint ManagedReal(int value);"#;
    for non_code in [
        r#"Check("interop", "public partial class Consumer { [System.Runtime.InteropServices.LibraryImport(\"fixture\")] public static partial int Call(); }");"#,
        r#"// [LibraryImport("ignored")]
/*
[DllImport("ignored")]
internal static extern void Ignored();
*/"#,
        r#"const string text = @"
[LibraryImport(""ignored"")]
internal static partial void Ignored();
";"#,
        r#"const string text = """
[DllImport("ignored")]
internal static extern void Ignored();
""";"#,
        r#"const string text = """"
""" [LibraryImport("ignored")] """
"""";"#,
        r#"var text = $"{{escaped}} {Call("nested")} [LibraryImport(\"ignored\")]";"#,
        r#"var text = $"{value:LibraryImport(} {global::Example.Value:DllImport(}";"#,
        r#"var text = $@"
{Call("nested")} [LibraryImport(""ignored"")]
";"#,
        r#"var text = @$"
{Call("nested")} [DllImport(""ignored"")]
";"#,
        r#"var text = $$"""
{literal braces} {{{Call("""nested""")}}} [LibraryImport("ignored")]
""";"#,
        r#"char quote = '"'; char apostrophe = '\''; char slash = '\\';
const string text = "字 [DllImport(\"ignored\")] \\\" still quoted";"#,
        r#"const string text = "// /* [LibraryImport(\"ignored\")]";"#,
    ] {
        let source = format!("{non_code}\n{real_import}");
        let expected_line = non_code.bytes().filter(|byte| *byte == b'\n').count() + 2;
        let mut imports = Vec::new();
        parse_managed_imports(Path::new("fixture.cs"), &source, &mut imports)
            .unwrap_or_else(|error| panic!("{error}\n{source}"));
        assert_eq!(imports.len(), 1, "{source}");
        assert_eq!(imports[0].symbol, "acacia_real");
        assert_eq!(imports[0].library, "\"acacia_ffi\"");
        assert_eq!(imports[0].line, expected_line);
        assert!(imports[0].cdecl);
        assert_eq!(imports[0].params[0].ty, "int");
    }
}

#[test]
fn managed_parser_preserves_import_arguments_while_removing_comments() {
    let source = r#"
        /* [LibraryImport("ignored")] */ [DllImport(
            "LibraryImport(", /* DllImport( */
            EntryPoint = "acacia_real",
            CallingConvention = CallingConvention.Cdecl)] // LibraryImport(
        /*
        [DllImport("ignored")]
        */
        internal /* a comment between tokens */ static extern uint ManagedReal();
    "#;
    let mut imports = Vec::new();
    parse_managed_imports(Path::new("fixture.cs"), source, &mut imports)
        .expect("comments do not change the import declaration");
    assert_eq!(imports.len(), 1);
    assert_eq!(imports[0].library, "\"LibraryImport(\"");
    assert_eq!(imports[0].symbol, "acacia_real");
    assert_eq!(imports[0].line, 2);
    assert!(imports[0].cdecl);
}

#[test]
fn managed_parser_rejects_unterminated_literals_and_comments() {
    for source in [
        "/* [LibraryImport(\"ignored\")]",
        "\"unterminated",
        "@\"unterminated",
        "\"\"\"unterminated",
        "'x",
        "$\"{Call(\"nested\")",
    ] {
        let error = parse_managed_imports(Path::new("fixture.cs"), source, &mut Vec::new())
            .expect_err("incomplete lexical regions must not hide native imports");
        assert!(error.contains("unterminated C#"), "{source}: {error}");
    }
}

#[test]
fn managed_parser_still_rejects_unparsed_imports_in_code() {
    let source = r#"
        // [DllImport("ignored")]
        class Fixture { [LibraryImport("acacia_ffi")] internal static partial void Call(); }
    "#;
    let error = parse_managed_imports(Path::new("fixture.cs"), source, &mut Vec::new())
        .expect_err("an unsupported declaration layout must still fail closed");
    assert!(
        error.contains("1 native import markers but parsed 0"),
        "{error}"
    );
}

#[test]
fn managed_parser_keeps_code_inside_string_interpolations() {
    let source = r#"
        var text = $"{((Func<uint>)(() => {
            [DllImport("acacia_ffi", CallingConvention = CallingConvention.Cdecl)]
            static extern uint acacia_local();
            return acacia_local();
        }))()}";
    "#;
    let mut imports = Vec::new();
    parse_managed_imports(Path::new("fixture.cs"), source, &mut imports)
        .expect("interpolated expressions are code, not literal text");
    assert_eq!(imports.len(), 1);
    assert_eq!(imports[0].symbol, "acacia_local");
    assert_eq!(imports[0].line, 3);
    assert!(imports[0].cdecl);
}
