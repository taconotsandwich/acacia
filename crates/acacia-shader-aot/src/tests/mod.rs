use super::*;

mod light_layout;
mod pbr_shading;

/// The keystone test: the real engine registries compose and fully
/// naga-validate, and the report's bookkeeping is consistent.
#[test]
fn engine_corpus_validates() {
    let report = validate_engine_corpus().unwrap_or_else(|e| panic!("{e}"));

    assert_eq!(report.crates.len(), ENGINE_SHADER_REGISTRIES.len());
    for (crate_report, (crate_name, sets)) in report.crates.iter().zip(ENGINE_SHADER_REGISTRIES) {
        assert_eq!(crate_report.crate_name, *crate_name);
        assert_eq!(crate_report.set_count, sets.len());
        let expected_variants: usize = sets.iter().map(|s| s.define_sets.len()).sum();
        assert_eq!(
            crate_report.variant_count, expected_variants,
            "{crate_name}: one composed variant per registered define set"
        );
        assert_eq!(crate_report.variants.len(), crate_report.variant_count);
        assert!(
            crate_report.set_count > 0,
            "{crate_name}: a registered crate must declare at least one set"
        );
    }

    assert_eq!(
        report.total_sets,
        report.crates.iter().map(|c| c.set_count).sum::<usize>()
    );
    assert_eq!(
        report.total_variants,
        report.crates.iter().map(|c| c.variant_count).sum::<usize>()
    );
}

/// Variant identity within one set is unique: no two composed variants of
/// the same set share a content key (defines are part of the key).
#[test]
fn content_keys_unique_within_each_set() {
    let report = validate_engine_corpus().unwrap_or_else(|e| panic!("{e}"));
    for crate_report in &report.crates {
        let mut keys: Vec<(&str, u64)> = crate_report
            .variants
            .iter()
            .map(|v| (v.set_name.as_str(), v.content_key))
            .collect();
        let before = keys.len();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(
            keys.len(),
            before,
            "{}: duplicate (set, content_key) pair",
            crate_report.crate_name
        );
    }
}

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
    assert!(err
        .failures
        .iter()
        .all(|f| f.crate_name == "doctored-crate"));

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
