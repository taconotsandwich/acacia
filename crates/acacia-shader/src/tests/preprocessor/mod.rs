use std::collections::BTreeSet;

use super::{preprocess, resolve_import_path};
use crate::source_provider::InMemorySourceProvider;

#[test]
fn passthrough_no_directives() {
    let source = "let x = 1.0;\nlet y = 2.0;\n";
    let provider = InMemorySourceProvider::new();
    let defines = BTreeSet::new();
    let output = preprocess("test.wgsl", source, &defines, &provider).unwrap();
    assert_eq!(output.wgsl, "let x = 1.0;\nlet y = 2.0;\n");
}

#[test]
fn source_map_matches_output() {
    let source = "line one\nline two\nline three\n";
    let provider = InMemorySourceProvider::new();
    let defines = BTreeSet::new();
    let output = preprocess("test.wgsl", source, &defines, &provider).unwrap();
    // 3 output lines; source map should have entries for lines 1, 2, 3
    let entry1 = output.source_map.lookup(1).unwrap();
    assert_eq!(entry1.source_file, "test.wgsl");
    assert_eq!(entry1.source_line, 1);

    let entry2 = output.source_map.lookup(2).unwrap();
    assert_eq!(entry2.source_file, "test.wgsl");
    assert_eq!(entry2.source_line, 2);

    let entry3 = output.source_map.lookup(3).unwrap();
    assert_eq!(entry3.source_file, "test.wgsl");
    assert_eq!(entry3.source_line, 3);
}

#[test]
fn define_no_value_creates_flag() {
    let source = "#define FOO\n#ifdef FOO\nlet x = 1.0;\n#endif\n";
    let provider = InMemorySourceProvider::new();
    let defines = BTreeSet::new();
    let output = preprocess("test.wgsl", source, &defines, &provider).unwrap();
    assert_eq!(output.wgsl, "let x = 1.0;\n");
}

#[test]
fn define_with_value_expands() {
    let source = "#define EPSILON 0.001\nlet e = EPSILON;\n";
    let provider = InMemorySourceProvider::new();
    let defines = BTreeSet::new();
    let output = preprocess("test.wgsl", source, &defines, &provider).unwrap();
    assert_eq!(output.wgsl, "let e = 0.001;\n");
}

#[test]
fn define_does_not_propagate_into_imports() {
    let mut provider = InMemorySourceProvider::new();
    // The imported file references THRESHOLD, which is only defined in parent.
    provider.insert("imported.wgsl", "let v = THRESHOLD;");
    let source = "#define THRESHOLD 42\n#import \"imported.wgsl\"\n";
    let defines = BTreeSet::new();
    let output = preprocess("main.wgsl", source, &defines, &provider).unwrap();
    // THRESHOLD should NOT have been replaced in the imported file.
    assert!(output.wgsl.contains("let v = THRESHOLD;"));
    assert!(!output.wgsl.contains("let v = 42;"));
}

#[test]
fn define_only_expands_after_definition() {
    // The line before #define should not be expanded.
    let source = "let before = EPSILON;\n#define EPSILON 0.001\nlet after = EPSILON;\n";
    let provider = InMemorySourceProvider::new();
    let defines = BTreeSet::new();
    let output = preprocess("test.wgsl", source, &defines, &provider).unwrap();
    let lines: Vec<&str> = output.wgsl.lines().collect();
    assert_eq!(lines[0], "let before = EPSILON;");
    assert_eq!(lines[1], "let after = 0.001;");
}

#[test]
fn multiple_defines() {
    let source = "#define A 1.0\n#define B 2.0\nlet x = A + B;\n";
    let provider = InMemorySourceProvider::new();
    let defines = BTreeSet::new();
    let output = preprocess("test.wgsl", source, &defines, &provider).unwrap();
    assert_eq!(output.wgsl, "let x = 1.0 + 2.0;\n");
}

#[test]
fn ifdef_true_path() {
    let source = "#define DEBUG\n#ifdef DEBUG\nlet debug = true;\n#endif\nlet other = 1;\n";
    let provider = InMemorySourceProvider::new();
    let defines = BTreeSet::new();
    let output = preprocess("test.wgsl", source, &defines, &provider).unwrap();
    assert!(output.wgsl.contains("let debug = true;"));
    assert!(output.wgsl.contains("let other = 1;"));
}

#[test]
fn ifdef_false_path() {
    let source = "#ifdef DEBUG\nlet debug = true;\n#endif\nlet other = 1;\n";
    let provider = InMemorySourceProvider::new();
    let defines = BTreeSet::new();
    let output = preprocess("test.wgsl", source, &defines, &provider).unwrap();
    assert!(!output.wgsl.contains("let debug = true;"));
    assert!(output.wgsl.contains("let other = 1;"));
}

#[test]
fn ifdef_else_branch() {
    let source = "#ifdef RELEASE\nlet mode = 0;\n#else\nlet mode = 1;\n#endif\n";
    let provider = InMemorySourceProvider::new();
    let defines = BTreeSet::new();
    let output = preprocess("test.wgsl", source, &defines, &provider).unwrap();
    assert!(!output.wgsl.contains("let mode = 0;"));
    assert!(output.wgsl.contains("let mode = 1;"));
}

#[test]
fn nested_ifdef() {
    let source = [
        "#define OUTER",
        "#ifdef OUTER",
        "#define INNER",
        "#ifdef INNER",
        "let x = 1;",
        "#endif",
        "let y = 2;",
        "#endif",
        "let z = 3;",
    ]
    .join("\n");
    let provider = InMemorySourceProvider::new();
    let defines = BTreeSet::new();
    let output = preprocess("test.wgsl", &source, &defines, &provider).unwrap();
    assert!(output.wgsl.contains("let x = 1;"));
    assert!(output.wgsl.contains("let y = 2;"));
    assert!(output.wgsl.contains("let z = 3;"));
}

#[test]
fn ifdef_checks_variant_defines() {
    let source = "#ifdef VARIANT_FLAG\nlet v = 99;\n#endif\n";
    let provider = InMemorySourceProvider::new();
    let mut defines = BTreeSet::new();
    defines.insert("VARIANT_FLAG".to_string());
    let output = preprocess("test.wgsl", source, &defines, &provider).unwrap();
    assert!(output.wgsl.contains("let v = 99;"));
}

#[test]
fn unclosed_ifdef_error() {
    let source = "#ifdef DEBUG\nlet x = 1;\n";
    let provider = InMemorySourceProvider::new();
    let defines = BTreeSet::new();
    let result = preprocess("test.wgsl", source, &defines, &provider);
    assert!(matches!(
        result,
        Err(crate::error::ShaderError::UnclosedIfdef { .. })
    ));
}

#[test]
fn unexpected_else_error() {
    let source = "let x = 1;\n#else\nlet y = 2;\n";
    let provider = InMemorySourceProvider::new();
    let defines = BTreeSet::new();
    let result = preprocess("test.wgsl", source, &defines, &provider);
    assert!(matches!(
        result,
        Err(crate::error::ShaderError::UnexpectedElse { .. })
    ));
}

#[test]
fn unexpected_endif_error() {
    let source = "let x = 1;\n#endif\n";
    let provider = InMemorySourceProvider::new();
    let defines = BTreeSet::new();
    let result = preprocess("test.wgsl", source, &defines, &provider);
    assert!(matches!(
        result,
        Err(crate::error::ShaderError::UnexpectedEndif { .. })
    ));
}

#[test]
fn import_basic() {
    let mut provider = InMemorySourceProvider::new();
    provider.insert("common.wgsl", "fn helper() -> f32 { return 1.0; }");
    let source = "#import \"common.wgsl\"\nfn main() { let x = helper(); }";
    let defines = BTreeSet::new();
    let output = preprocess("main.wgsl", source, &defines, &provider).unwrap();
    assert!(output.wgsl.contains("fn helper()"));
    assert!(output.wgsl.contains("fn main()"));
    assert!(output.dependencies.contains("common.wgsl"));
}

#[test]
fn import_include_guard() {
    let mut provider = InMemorySourceProvider::new();
    provider.insert("util.wgsl", "fn util() {}");
    // Import the same file twice; it should appear only once in the output.
    let source = "#import \"util.wgsl\"\n#import \"util.wgsl\"\nfn main() {}";
    let defines = BTreeSet::new();
    let output = preprocess("main.wgsl", source, &defines, &provider).unwrap();
    let count = output.wgsl.matches("fn util()").count();
    assert_eq!(count, 1);
}

#[test]
fn import_not_found_error() {
    let provider = InMemorySourceProvider::new();
    let source = "#import \"missing.wgsl\"\nfn main() {}";
    let defines = BTreeSet::new();
    let result = preprocess("main.wgsl", source, &defines, &provider);
    assert!(matches!(
        result,
        Err(crate::error::ShaderError::ImportNotFound { .. })
    ));
}

#[test]
fn import_circular_error() {
    let mut provider = InMemorySourceProvider::new();
    // a.wgsl imports b.wgsl, b.wgsl imports a.wgsl
    provider.insert("a.wgsl", "#import \"b.wgsl\"\nfn a() {}");
    provider.insert("b.wgsl", "#import \"a.wgsl\"\nfn b() {}");
    let source = "#import \"a.wgsl\"\nfn main() {}";
    let defines = BTreeSet::new();
    let result = preprocess("main.wgsl", source, &defines, &provider);
    assert!(matches!(
        result,
        Err(crate::error::ShaderError::CircularImport { .. })
    ));
}

#[test]
fn import_relative_path() {
    let mut provider = InMemorySourceProvider::new();
    provider.insert("shaders/common/math.wgsl", "fn math_fn() {}");
    // pbr.wgsl imports ../common/math.wgsl which resolves to shaders/common/math.wgsl
    let source = "#import \"../common/math.wgsl\"\nfn pbr() {}";
    let defines = BTreeSet::new();
    let output = preprocess("shaders/pbr/pbr.wgsl", source, &defines, &provider).unwrap();
    assert!(output.wgsl.contains("fn math_fn()"));
    assert!(output.dependencies.contains("shaders/common/math.wgsl"));
}

#[test]
fn resolve_import_path_relative() {
    let resolved = resolve_import_path("shaders/pbr/pbr.wgsl", "../common/math.wgsl");
    assert_eq!(resolved, "shaders/common/math.wgsl");
}

#[test]
fn namespaced_import_path_is_absolute() {
    let resolved =
        resolve_import_path("assets/shaders/lapwing.wgsl", "@acacia/render/surface.wgsl");
    assert_eq!(resolved, "@acacia/render/surface.wgsl");
}

#[test]
fn word_boundary_define_no_partial_match() {
    // EPSILON should not match inside MY_EPSILON
    let source = "#define EPSILON 0.001\nlet a = MY_EPSILON + EPSILON;\n";
    let provider = InMemorySourceProvider::new();
    let defines = BTreeSet::new();
    let output = preprocess("test.wgsl", source, &defines, &provider).unwrap();
    assert!(output.wgsl.contains("MY_EPSILON"));
    assert!(output.wgsl.contains("0.001"));
    // MY_EPSILON should remain unexpanded
    assert!(!output.wgsl.contains("MY_0.001"));
}

#[test]
fn nested_ifdef_outer_false_inner_true() {
    // When outer is false, inner content must NOT appear even if inner condition is true.
    let source = [
        "#ifdef OUTER",
        "#define INNER",
        "#ifdef INNER",
        "let x = 1;",
        "#endif",
        "#endif",
    ]
    .join("\n");
    let provider = InMemorySourceProvider::new();
    let defines = BTreeSet::new();
    let output = preprocess("test.wgsl", &source, &defines, &provider).unwrap();
    assert!(output.wgsl.is_empty() || !output.wgsl.contains("let x = 1;"));
}

#[test]
fn ifdef_forward_reference_define() {
    // #ifdef for a symbol defined AFTER the #ifdef should be false.
    let source = "#ifdef LATE\nlet x = 1;\n#endif\n#define LATE\n";
    let provider = InMemorySourceProvider::new();
    let defines = BTreeSet::new();
    let output = preprocess("test.wgsl", source, &defines, &provider).unwrap();
    assert!(!output.wgsl.contains("let x = 1;"));
}

#[test]
fn define_in_import_does_not_leak_to_parent() {
    let mut provider = InMemorySourceProvider::new();
    provider.insert("child.wgsl", "#define CHILD_VAL 99\nlet child = CHILD_VAL;");
    let source = "#import \"child.wgsl\"\nlet parent = CHILD_VAL;\n";
    let defines = BTreeSet::new();
    let output = preprocess("main.wgsl", source, &defines, &provider).unwrap();
    // child.wgsl should have expanded CHILD_VAL to 99
    assert!(output.wgsl.contains("let child = 99;"));
    // parent line should NOT have CHILD_VAL expanded
    assert!(output.wgsl.contains("let parent = CHILD_VAL;"));
}

#[test]
fn define_rejects_at_prefix() {
    let source = "#define @FOO 1\nlet x = @FOO;\n";
    let provider = InMemorySourceProvider::new();
    let defines = BTreeSet::new();
    let result = preprocess("test.wgsl", source, &defines, &provider);
    assert!(matches!(
        result,
        Err(crate::error::ShaderError::InvalidDefine { .. })
    ));
}

#[test]
fn define_rejects_numeric_start() {
    let source = "#define 123FOO 1\nlet x = 1;\n";
    let provider = InMemorySourceProvider::new();
    let defines = BTreeSet::new();
    let result = preprocess("test.wgsl", source, &defines, &provider);
    assert!(matches!(
        result,
        Err(crate::error::ShaderError::InvalidDefine { .. })
    ));
}

#[test]
fn define_accepts_underscore_prefix() {
    let source = "#define _FOO 1\nlet x = _FOO;\n";
    let provider = InMemorySourceProvider::new();
    let defines = BTreeSet::new();
    let output = preprocess("test.wgsl", source, &defines, &provider).unwrap();
    assert!(output.wgsl.contains("let x = 1;"));
}

#[test]
fn define_accepts_normal_identifier() {
    let source = "#define MAX_LIGHTS 256\nlet x = MAX_LIGHTS;\n";
    let provider = InMemorySourceProvider::new();
    let defines = BTreeSet::new();
    let output = preprocess("test.wgsl", source, &defines, &provider).unwrap();
    assert!(output.wgsl.contains("let x = 256;"));
}

#[test]
fn define_rejects_special_chars() {
    let source = "#define FOO-BAR 1\n";
    let provider = InMemorySourceProvider::new();
    let defines = BTreeSet::new();
    let result = preprocess("test.wgsl", source, &defines, &provider);
    assert!(matches!(
        result,
        Err(crate::error::ShaderError::InvalidDefine { .. })
    ));
}
