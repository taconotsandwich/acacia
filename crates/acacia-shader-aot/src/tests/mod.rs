use super::*;

#[cfg(feature = "acacia-rendering3d")]
mod corpus;
#[cfg(feature = "acacia-rendering3d")]
mod light_layout;
#[cfg(feature = "acacia-rendering3d")]
mod pbr_shading;

const GOOD_WGSL: &str = "fn ok() -> f32 { return 1.0; }\n";
const BROKEN_WGSL: &str = "fn bad( -> f32 {\n";

/// A doctored bad variant surfaces with crate + set + defines context,
/// and failures aggregate across sets instead of stopping at the first.
#[test]
fn doctored_bad_variants_aggregate_with_context() {
    const DOCTORED: &[ShaderVariantSet] = &[
        ShaderVariantSet {
            name: "good_set",
            root_path: "good.wgsl",
            root_source: GOOD_WGSL,
            includes: &[],
            define_sets: &[&[]],
        },
        ShaderVariantSet {
            name: "broken_syntax",
            root_path: "broken.wgsl",
            root_source: BROKEN_WGSL,
            includes: &[],
            define_sets: &[&["SOME_FLAG"]],
        },
        ShaderVariantSet {
            name: "broken_types",
            root_path: "types.wgsl",
            root_source: "@group(0) @binding(0) var<uniform> data: array<f32>;\n",
            includes: &[],
            define_sets: &[&[]],
        },
    ];

    let err = validate_registries(&[("doctored-crate", DOCTORED)])
        .expect_err("doctored registry must fail");

    assert_eq!(err.failures.len(), 2, "both broken sets must be reported");
    assert!(
        err.failures
            .iter()
            .all(|f| f.crate_name == "doctored-crate")
    );

    let syntax = &err.failures[0];
    assert_eq!(syntax.error.set_name, "broken_syntax");
    assert_eq!(
        syntax.error.defines,
        std::iter::once("SOME_FLAG".to_string()).collect::<BTreeSet<_>>()
    );
    assert!(
        syntax.error.message.contains("[broken.wgsl:1]"),
        "expected rewritten span in:\n{}",
        syntax.error.message
    );

    let rendered = err.to_string();
    assert!(rendered.contains("crate 'doctored-crate'"), "{rendered}");
    assert!(rendered.contains("broken_syntax"), "{rendered}");
    assert!(rendered.contains("broken_types"), "{rendered}");
}

/// A fully clean doctored registry reports exact counts and keys.
#[test]
fn report_counts_composed_variants_per_define_set() {
    const SMALL: &[ShaderVariantSet] = &[ShaderVariantSet {
        name: "flagged",
        root_path: "flagged.wgsl",
        root_source: "#ifdef FLAG\nfn a() -> f32 { return 1.0; }\n#else\nfn b() -> f32 { return 2.0; }\n#endif\n",
        includes: &[],
        define_sets: &[&[], &["FLAG"]],
    }];

    let report = validate_registries(&[("small", SMALL)]).unwrap();
    assert_eq!(report.total_sets, 1);
    assert_eq!(report.total_variants, 2);
    let variants = &report.crates[0].variants;
    assert_eq!(variants.len(), 2);
    assert_ne!(
        variants[0].content_key, variants[1].content_key,
        "defines participate in the content key"
    );
}
