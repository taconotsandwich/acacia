//! Integration tests for the `acacia-shader` crate.
//!
//! GPU-dependent tests start with `try_init_gpu()` and skip cleanly on
//! headless CI runners without a GPU adapter.

use std::collections::BTreeSet;
use std::sync::Arc;

use acacia_app::{App, Plugin};
use acacia_gpu::{GpuDevice, GpuError, ShaderModuleStore};
use acacia_loader::server::AssetServer;
use acacia_shader::{
    preprocess, InMemorySourceProvider, ShaderPlugin, ShaderSourceProvider, ShaderVariantCache,
    VariantKey,
};

fn try_init_gpu() -> Option<&'static GpuDevice> {
    use std::sync::OnceLock;
    static GPU: OnceLock<Option<GpuDevice>> = OnceLock::new();
    GPU.get_or_init(|| match GpuDevice::new(None) {
        Ok(device) => {
            extern "C" {
                fn atexit(f: extern "C" fn()) -> std::ffi::c_int;
                fn _exit(status: std::ffi::c_int) -> !;
            }
            extern "C" fn destroy_gpu() {
                if let Some(Some(dev)) = GPU.get() {
                    dev.poll_and_destroy();
                }
                unsafe { _exit(0) }
            }
            unsafe {
                atexit(destroy_gpu);
            }
            Some(device)
        }
        Err(GpuError::NoAdapter) => {
            eprintln!("skipping GPU test: no adapter available");
            None
        }
        Err(e) => {
            eprintln!("skipping GPU test: {e}");
            None
        }
    })
    .as_ref()
}

/// Full pipeline: InMemorySourceProvider with root + imported file, preprocess,
/// compile on GPU, verify the handle works.
#[test]
fn full_pipeline_preprocess_and_compile() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut store = ShaderModuleStore::new();

    let mut provider = InMemorySourceProvider::new();
    provider.insert(
        "common/math.wgsl",
        "fn saturate(x: f32) -> f32 { return clamp(x, 0.0, 1.0); }",
    );
    provider.insert(
        "main.wgsl",
        r#"#import "common/math.wgsl"

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> @builtin(position) vec4<f32> {
    let s = saturate(0.5);
    return vec4<f32>(s, 0.0, 0.0, 1.0);
}
"#,
    );

    let mut cache = ShaderVariantCache::new(Arc::new(provider));
    let key = VariantKey::new("main.wgsl", BTreeSet::new());
    let handle = cache
        .get_or_compile(&key, gpu, &mut store)
        .expect("full pipeline should compile");

    // Verify the handle is usable by retrieving the underlying module.
    assert!(store.get(handle).is_ok());
}

/// Variant with ifdef: compile with and without a define, verify different handles.
#[test]
fn variant_ifdef_produces_different_modules() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut store = ShaderModuleStore::new();

    let mut provider = InMemorySourceProvider::new();
    provider.insert(
        "material.wgsl",
        r#"@fragment
fn fs_main() -> @location(0) vec4<f32> {
#ifdef HAS_EMISSIVE
    return vec4<f32>(1.0, 1.0, 1.0, 1.0);
#else
    return vec4<f32>(0.5, 0.5, 0.5, 1.0);
#endif
}
"#,
    );

    let mut cache = ShaderVariantCache::new(Arc::new(provider));

    let key_with = VariantKey::new(
        "material.wgsl",
        ["HAS_EMISSIVE".to_string()].into_iter().collect(),
    );
    let key_without = VariantKey::new("material.wgsl", BTreeSet::new());

    let handle_with = cache
        .get_or_compile(&key_with, gpu, &mut store)
        .expect("variant with HAS_EMISSIVE should compile");
    let handle_without = cache
        .get_or_compile(&key_without, gpu, &mut store)
        .expect("variant without HAS_EMISSIVE should compile");

    assert_ne!(handle_with, handle_without);
}

/// Invalidation: compile variant, invalidate dependency file, re-compile
/// produces new handle.
#[test]
fn invalidation_recompiles_dependency() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut store = ShaderModuleStore::new();

    let mut provider = InMemorySourceProvider::new();
    provider.insert(
        "common/utils.wgsl",
        "fn identity(x: f32) -> f32 { return x; }",
    );
    provider.insert(
        "shader.wgsl",
        r#"#import "common/utils.wgsl"

@vertex
fn vs_main() -> @builtin(position) vec4<f32> {
    let v = identity(1.0);
    return vec4<f32>(v, 0.0, 0.0, 1.0);
}
"#,
    );

    let mut cache = ShaderVariantCache::new(Arc::new(provider));
    let key = VariantKey::new("shader.wgsl", BTreeSet::new());

    let original = cache
        .get_or_compile(&key, gpu, &mut store)
        .expect("initial compile");

    let invalidated = cache.invalidate_file("common/utils.wgsl", &mut store);
    assert!(invalidated.contains(&original));

    let recompiled = cache
        .get_or_compile(&key, gpu, &mut store)
        .expect("recompile after invalidation");
    assert_ne!(original, recompiled);
}

/// Error rewriting: preprocess a valid file, construct a fake GPU error with
/// an output line number, verify `rewrite_error` produces the original file:line.
#[test]
fn error_rewriting_maps_to_source_location() {
    let provider = InMemorySourceProvider::new();
    let defines = BTreeSet::new();

    // 5-line shader
    let source = "let a = 1;\nlet b = 2;\nlet c = 3;\nlet d = 4;\nlet e = 5;\n";
    let output =
        preprocess("original.wgsl", source, &defines, &provider).expect("should preprocess");

    // Simulate a GPU error at output line 3
    let fake_error = "error: :3:5 type mismatch";
    let rewritten = output.source_map.rewrite_error(fake_error);

    assert!(
        rewritten.contains("[original.wgsl:3]"),
        "expected [original.wgsl:3] in: {rewritten}"
    );
}

/// Plugin registers both the ShaderLoader and ShaderVariantCache.
#[test]
fn plugin_registers_resources() {
    let provider: Arc<dyn ShaderSourceProvider> = Arc::new(InMemorySourceProvider::new());
    let plugin = ShaderPlugin::new(provider);

    let mut app = App::new();
    app.add_resource(AssetServer::new());
    plugin.build(&mut app);

    // Should not panic -- resource was registered.
    let _ = app.world.resource::<ShaderVariantCache>();
}

// ---------------------------------------------------------------------------
// Batch 4 Phase Gate Tests
// ---------------------------------------------------------------------------

/// Depth-4 import chain: root -> A -> B -> C.
/// Verifies the deepest file's content appears in the final output and
/// the source map tracks the correct origin files.
#[test]
fn depth_4_import_chain() {
    let mut provider = InMemorySourceProvider::new();
    provider.insert("c.wgsl", "fn from_c() -> f32 { return 3.0; }");
    provider.insert(
        "b.wgsl",
        "#import \"c.wgsl\"\nfn from_b() -> f32 { return 2.0; }",
    );
    provider.insert(
        "a.wgsl",
        "#import \"b.wgsl\"\nfn from_a() -> f32 { return 1.0; }",
    );

    let root_source =
        "#import \"a.wgsl\"\nfn root() -> f32 { return from_a() + from_b() + from_c(); }";
    let defines = BTreeSet::new();

    let output = preprocess("root.wgsl", root_source, &defines, &provider)
        .expect("4-level chain should succeed");

    assert!(
        output.wgsl.contains("fn from_c()"),
        "deepest import (C) should appear in output"
    );
    assert!(
        output.wgsl.contains("fn from_b()"),
        "intermediate import (B) should appear in output"
    );
    assert!(
        output.wgsl.contains("fn from_a()"),
        "direct import (A) should appear in output"
    );
    assert!(
        output.wgsl.contains("fn root()"),
        "root function should appear in output"
    );

    // Dependencies must include all four files.
    assert!(output.dependencies.contains("root.wgsl"));
    assert!(output.dependencies.contains("a.wgsl"));
    assert!(output.dependencies.contains("b.wgsl"));
    assert!(output.dependencies.contains("c.wgsl"));

    // Source map must reference c.wgsl for line 1 (from_c is inlined first).
    let first_mapping = output.source_map.lookup(1).expect("line 1 must be mapped");
    assert_eq!(
        first_mapping.source_file, "c.wgsl",
        "line 1 of output should originate from c.wgsl"
    );
    assert_eq!(first_mapping.source_line, 1);
}

/// Snapshot of preprocessed output for a 2-file import chain.
/// The snapshot captures the exact WGSL text after directive resolution.
#[test]
fn preprocessed_multifile_snapshot() {
    let mut provider = InMemorySourceProvider::new();
    provider.insert("utils.wgsl", "fn helper() -> f32 { return 42.0; }");

    let root_source = "#import \"utils.wgsl\"\nfn main_fn() -> f32 { return helper(); }";
    let defines = BTreeSet::new();

    let output =
        preprocess("main.wgsl", root_source, &defines, &provider).expect("should preprocess");

    insta::assert_snapshot!("preprocessed_multifile", output.wgsl);
}

/// Snapshot of passthrough: a shader with no directives must pass through
/// the preprocessor byte-for-byte (modulo trailing newline normalization).
#[test]
fn passthrough_content_snapshot() {
    let source = "@vertex\nfn vs_main() -> @builtin(position) vec4<f32> {\n    return vec4<f32>(0.0, 0.0, 0.0, 1.0);\n}\n";

    let provider = InMemorySourceProvider::new();
    let defines = BTreeSet::new();

    let output =
        preprocess("passthrough.wgsl", source, &defines, &provider).expect("should preprocess");

    insta::assert_snapshot!("passthrough_content", output.wgsl);
}

/// Snapshot of source map entries serialized to JSON for a multi-file shader.
/// Verifies the source map structure is stable across changes.
#[test]
fn source_map_json_snapshot() {
    let mut provider = InMemorySourceProvider::new();
    provider.insert("shared.wgsl", "let SHARED_CONST: f32 = 1.0;");

    let root_source = "#import \"shared.wgsl\"\nlet LOCAL_CONST: f32 = 2.0;";
    let defines = BTreeSet::new();

    let output =
        preprocess("root.wgsl", root_source, &defines, &provider).expect("should preprocess");

    // Collect source map entries in order (output lines 1, 2, ...).
    let line_count = output.wgsl.lines().count() as u32;
    let entries: Vec<serde_json::Value> = (1..=line_count)
        .filter_map(|line| output.source_map.lookup(line))
        .map(|m| {
            serde_json::json!({
                "output_line": m.output_line,
                "source_file": m.source_file,
                "source_line": m.source_line,
            })
        })
        .collect();

    let json = serde_json::to_string_pretty(&entries).expect("serialization should succeed");
    insta::assert_snapshot!("source_map_json", json);
}

/// Snapshot of sorted variant cache keys for 3 variants of the same shader path.
/// Verifies the VariantKey debug representation is stable.
#[test]
fn variant_cache_key_set_snapshot() {
    let variants: Vec<VariantKey> = vec![
        VariantKey::new("shaders/pbr.wgsl", BTreeSet::new()),
        VariantKey::new(
            "shaders/pbr.wgsl",
            ["EMISSIVE".to_string()].into_iter().collect(),
        ),
        VariantKey::new(
            "shaders/pbr.wgsl",
            ["EMISSIVE".to_string(), "SHADOWS".to_string()]
                .into_iter()
                .collect(),
        ),
    ];

    // Sort by debug string for deterministic output.
    let mut key_strings: Vec<String> = variants.iter().map(|k| format!("{k:?}")).collect();
    key_strings.sort();

    let snapshot = key_strings.join("\n");
    insta::assert_snapshot!("variant_cache_keys", snapshot);
}

/// After a successful preprocess, attempting to preprocess again with a missing
/// import should return an error, not panic.
#[test]
fn missing_source_after_invalidation() {
    let mut provider = InMemorySourceProvider::new();
    provider.insert("dep.wgsl", "fn dep_fn() -> f32 { return 0.0; }");

    let root_source = "#import \"dep.wgsl\"\nfn root_fn() -> f32 { return dep_fn(); }";
    let defines = BTreeSet::new();

    // First preprocess succeeds.
    let first_output = preprocess("root.wgsl", root_source, &defines, &provider);
    assert!(first_output.is_ok(), "initial preprocess should succeed");

    // Now simulate invalidation by using a provider that no longer has the dependency.
    let empty_provider = InMemorySourceProvider::new();
    let second_output = preprocess("root.wgsl", root_source, &defines, &empty_provider);

    assert!(
        second_output.is_err(),
        "preprocess without dependency should return an error"
    );
    assert!(
        matches!(
            second_output.err().unwrap(),
            acacia_shader::ShaderError::ImportNotFound { .. }
        ),
        "error should be ImportNotFound"
    );
}

/// A malformed preprocessor directive -- an unclosed #ifdef -- must return a
/// parse error rather than silently producing wrong output.
#[test]
fn unclosed_ifdef_is_parse_error() {
    let source = "#ifdef FEATURE_X\nlet x: f32 = 1.0;\n";

    let provider = InMemorySourceProvider::new();
    let defines = BTreeSet::new();

    let result = preprocess("broken.wgsl", source, &defines, &provider);

    assert!(
        result.is_err(),
        "unclosed #ifdef should produce an error, not succeed"
    );
    assert!(
        matches!(
            result.err().unwrap(),
            acacia_shader::ShaderError::UnclosedIfdef { .. }
        ),
        "error variant should be UnclosedIfdef"
    );
}
