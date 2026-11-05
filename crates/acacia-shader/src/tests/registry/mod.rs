use super::*;

const STATIC_WGSL: &str = r#"@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> @builtin(position) vec4<f32> {
var pos = array<vec2<f32>, 3>(
    vec2<f32>(-1.0, -1.0),
    vec2<f32>( 3.0, -1.0),
    vec2<f32>(-1.0,  3.0),
);
return vec4<f32>(pos[idx], 0.0, 1.0);
}

@fragment
fn fs_main() -> @location(0) vec4<f32> {
return vec4<f32>(1.0, 0.0, 1.0, 1.0);
}
"#;

const COMMON_WGSL: &str = r#"fn luminance(c: vec3<f32>) -> f32 {
return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}
"#;

const LIT_ROOT_WGSL: &str = r#"#import "common.wgsl"

@fragment
fn fs_main() -> @location(0) vec4<f32> {
#ifdef GRAYSCALE
let l = luminance(vec3<f32>(1.0, 0.5, 0.25));
return vec4<f32>(l, l, l, 1.0);
#else
return vec4<f32>(1.0, 0.5, 0.25, 1.0);
#endif
}
"#;

fn defines(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|d| (*d).to_string()).collect()
}

#[test]
fn multi_variant_set_passes() {
    let set = ShaderVariantSet {
        name: "lit",
        root_path: "lit.wgsl",
        root_source: LIT_ROOT_WGSL,
        includes: &[("common.wgsl", COMMON_WGSL)],
        define_sets: &[&[], &["GRAYSCALE"]],
    };

    let variants = validate_variant_set(&set).expect("both variants should validate");
    assert_eq!(variants.len(), 2);

    let plain = &variants[0];
    assert_eq!(plain.set_name, "lit");
    assert!(plain.defines.is_empty());
    assert!(
        plain
            .wgsl
            .contains("return vec4<f32>(1.0, 0.5, 0.25, 1.0);")
    );
    assert!(!plain.wgsl.contains("luminance(vec3<f32>"));

    let gray = &variants[1];
    assert_eq!(gray.defines, defines(&["GRAYSCALE"]));
    assert!(gray.wgsl.contains("let l = luminance"));
    assert!(!gray.wgsl.contains("return vec4<f32>(1.0, 0.5, 0.25, 1.0);"));

    assert_ne!(plain.content_key, gray.content_key);
}

#[test]
fn static_module_representation() {
    let set = ShaderVariantSet {
        name: "fullscreen",
        root_path: "fullscreen.wgsl",
        root_source: STATIC_WGSL,
        includes: &[],
        define_sets: &[&[]],
    };

    let variants = validate_variant_set(&set).expect("static module should validate");
    assert_eq!(variants.len(), 1);
    assert!(variants[0].defines.is_empty());
    assert_eq!(variants[0].wgsl, STATIC_WGSL);
    assert_eq!(
        variants[0].content_key,
        content_key(STATIC_WGSL, &BTreeSet::new())
    );
}

#[test]
fn syntax_error_reports_variant_and_span() {
    let set = ShaderVariantSet {
        name: "broken_syntax",
        root_path: "broken.wgsl",
        root_source: "fn oops( -> f32 {\n    return 1.0;\n}\n",
        includes: &[],
        define_sets: &[&[]],
    };

    let err = validate_variant_set(&set).expect_err("syntax error must fail");
    assert_eq!(err.set_name, "broken_syntax");
    assert!(err.defines.is_empty());
    assert!(
        err.message.contains("[broken.wgsl:1]"),
        "expected span rewritten to [broken.wgsl:1] in:\n{}",
        err.message
    );
}

#[test]
fn syntax_error_maps_into_include() {
    let set = ShaderVariantSet {
        name: "broken_include",
        root_path: "root.wgsl",
        root_source: "#import \"bad_common.wgsl\"\nfn ok() -> f32 { return 1.0; }\n",
        includes: &[(
            "bad_common.wgsl",
            "fn fine() -> f32 { return 2.0; }\nfn bad( -> f32 {}\n",
        )],
        define_sets: &[&[]],
    };

    let err = validate_variant_set(&set).expect_err("include syntax error must fail");
    assert_eq!(err.set_name, "broken_include");
    assert!(
        err.message.contains("[bad_common.wgsl:2]"),
        "expected span rewritten to [bad_common.wgsl:2] in:\n{}",
        err.message
    );
}

#[test]
fn validation_error_reports_variant_and_span() {
    // Parses fine; fails naga validation (runtime-sized array in uniform space).
    let set = ShaderVariantSet {
        name: "broken_types",
        root_path: "types.wgsl",
        root_source: "@group(0) @binding(0) var<uniform> data: array<f32>;\n",
        includes: &[],
        define_sets: &[&["UNUSED_FLAG"]],
    };

    let err = validate_variant_set(&set).expect_err("validation error must fail");
    assert_eq!(err.set_name, "broken_types");
    assert_eq!(err.defines, defines(&["UNUSED_FLAG"]));
    assert!(
        err.message.contains("[types.wgsl:1]"),
        "expected span rewritten to [types.wgsl:1] in:\n{}",
        err.message
    );
}

#[test]
fn preprocess_error_reports_variant() {
    let set = ShaderVariantSet {
        name: "missing_import",
        root_path: "root.wgsl",
        root_source: "#import \"nope.wgsl\"\n",
        includes: &[],
        define_sets: &[&[]],
    };

    let err = validate_variant_set(&set).expect_err("missing import must fail");
    assert_eq!(err.set_name, "missing_import");
    assert!(
        err.message.contains("nope.wgsl"),
        "expected missing path in:\n{}",
        err.message
    );
}

#[test]
fn content_key_is_define_sensitive_and_stable() {
    let wgsl = "fn f() -> f32 { return 1.0; }\n";
    let none = BTreeSet::new();
    assert_eq!(content_key(wgsl, &none), content_key(wgsl, &none));
    assert_ne!(
        content_key(wgsl, &none),
        content_key(wgsl, &defines(&["A"]))
    );
    assert_ne!(
        content_key(wgsl, &defines(&["A"])),
        content_key(wgsl, &defines(&["B"]))
    );
}
