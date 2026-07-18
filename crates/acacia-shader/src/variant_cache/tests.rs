use std::collections::BTreeSet;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use acacia_gpu::{GpuDevice, GpuError, ShaderModuleStore};

use crate::source_provider::InMemorySourceProvider;

use super::{content_key, ShaderVariantCache, VariantKey};

fn try_init_gpu() -> Option<&'static GpuDevice> {
    use std::mem::ManuallyDrop;
    use std::sync::OnceLock;
    static GPU: OnceLock<Option<ManuallyDrop<GpuDevice>>> = OnceLock::new();
    GPU.get_or_init(|| match GpuDevice::new(None) {
        Ok(device) => Some(ManuallyDrop::new(device)),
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
    .map(|d| &**d)
}

const VALID_WGSL: &str = r#"@vertex
fn vs_main() -> @builtin(position) vec4<f32> {
    return vec4<f32>(0.0, 0.0, 0.0, 1.0);
}"#;

const IFDEF_WGSL: &str = r#"#ifdef USE_COLOR
@fragment
fn fs_main() -> @location(0) vec4<f32> {
    return vec4<f32>(1.0, 0.0, 0.0, 1.0);
}
#else
@fragment
fn fs_main() -> @location(0) vec4<f32> {
    return vec4<f32>(0.0, 1.0, 0.0, 1.0);
}
#endif"#;

// Test 1: variant_key_equality (pure, no GPU)
#[test]
fn variant_key_equality() {
    let defines_a: BTreeSet<String> = ["FEATURE_X".to_string()].into_iter().collect();
    let defines_b: BTreeSet<String> = ["FEATURE_X".to_string()].into_iter().collect();
    let defines_c: BTreeSet<String> = ["FEATURE_Y".to_string()].into_iter().collect();

    let key_a = VariantKey::new("shaders/test.wgsl", defines_a.clone());
    let key_b = VariantKey::new("shaders/test.wgsl", defines_b.clone());
    let key_c = VariantKey::new("shaders/test.wgsl", defines_c.clone());

    assert_eq!(
        key_a, key_b,
        "keys with same path and defines should be equal"
    );
    assert_ne!(
        key_a, key_c,
        "keys with different defines should not be equal"
    );
}

// Test 2: variant_key_hash (pure, no GPU)
#[test]
fn variant_key_hash() {
    let defines: BTreeSet<String> = ["SHADOW_ON".to_string()].into_iter().collect();

    let key_a = VariantKey::new("shaders/shadow.wgsl", defines.clone());
    let key_b = VariantKey::new("shaders/shadow.wgsl", defines.clone());

    let mut map: HashMap<VariantKey, u32> = HashMap::new();
    map.insert(key_a.clone(), 42);

    let retrieved = map.get(&key_b);
    assert_eq!(
        retrieved,
        Some(&42),
        "same key should retrieve same value from HashMap"
    );

    let mut hasher_a = std::collections::hash_map::DefaultHasher::new();
    let mut hasher_b = std::collections::hash_map::DefaultHasher::new();
    key_a.hash(&mut hasher_a);
    key_b.hash(&mut hasher_b);
    assert_eq!(
        hasher_a.finish(),
        hasher_b.finish(),
        "same keys should produce same hash"
    );
}

// Test 3: compile_valid_shader (GPU)
#[test]
fn compile_valid_shader() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut store = ShaderModuleStore::new();

    let mut provider = InMemorySourceProvider::new();
    provider.insert("shaders/valid.wgsl", VALID_WGSL);

    let mut cache = ShaderVariantCache::new(Arc::new(provider));
    let key = VariantKey::new("shaders/valid.wgsl", BTreeSet::new());

    let result = cache.get_or_compile(&key, gpu, &mut store);
    assert!(result.is_ok(), "valid WGSL should compile successfully");
}

// Test 4: same_key_returns_same_handle (GPU)
#[test]
fn same_key_returns_same_handle() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut store = ShaderModuleStore::new();

    let mut provider = InMemorySourceProvider::new();
    provider.insert("shaders/cached.wgsl", VALID_WGSL);

    let mut cache = ShaderVariantCache::new(Arc::new(provider));
    let key = VariantKey::new("shaders/cached.wgsl", BTreeSet::new());

    let handle_a = cache
        .get_or_compile(&key, gpu, &mut store)
        .expect("first compile should succeed");
    let handle_b = cache
        .get_or_compile(&key, gpu, &mut store)
        .expect("second compile should succeed");

    assert_eq!(
        handle_a, handle_b,
        "same key should return the same cached handle"
    );
}

// Test 5: different_defines_different_handles (GPU)
#[test]
fn different_defines_different_handles() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut store = ShaderModuleStore::new();

    let mut provider = InMemorySourceProvider::new();
    provider.insert("shaders/ifdef.wgsl", IFDEF_WGSL);

    let mut cache = ShaderVariantCache::new(Arc::new(provider));

    let defines_with_color: BTreeSet<String> = ["USE_COLOR".to_string()].into_iter().collect();
    let defines_without_color: BTreeSet<String> = BTreeSet::new();

    let key_a = VariantKey::new("shaders/ifdef.wgsl", defines_with_color);
    let key_b = VariantKey::new("shaders/ifdef.wgsl", defines_without_color);

    let handle_a = cache
        .get_or_compile(&key_a, gpu, &mut store)
        .expect("variant with USE_COLOR should compile");
    let handle_b = cache
        .get_or_compile(&key_b, gpu, &mut store)
        .expect("variant without USE_COLOR should compile");

    assert_ne!(
        handle_a, handle_b,
        "different defines should produce different handles"
    );
}

// Test 6: invalid_wgsl_returns_fallback (GPU)
// Invalid WGSL returns the magenta fallback handle (not an error) so
// rendering always has a valid shader module to bind.
#[test]
fn invalid_wgsl_returns_fallback() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut store = ShaderModuleStore::new();

    let mut provider = InMemorySourceProvider::new();
    provider.insert("shaders/broken.wgsl", "this is not valid wgsl !@#$%");

    let mut cache = ShaderVariantCache::new(Arc::new(provider));
    let key = VariantKey::new("shaders/broken.wgsl", BTreeSet::new());

    let result = cache.get_or_compile(&key, gpu, &mut store);
    assert!(
        result.is_ok(),
        "invalid WGSL should return the magenta fallback handle, not an error"
    );

    // Requesting the same broken shader again should return the same fallback handle.
    let result2 = cache.get_or_compile(&key, gpu, &mut store);
    assert_eq!(
        result.unwrap(),
        result2.unwrap(),
        "repeated fallback should return the same handle"
    );
}

// Test 7: invalidate_file_removes_entries (GPU)
#[test]
fn invalidate_file_removes_entries() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut store = ShaderModuleStore::new();

    let mut provider = InMemorySourceProvider::new();
    provider.insert("shaders/hot.wgsl", VALID_WGSL);

    let mut cache = ShaderVariantCache::new(Arc::new(provider));
    let key = VariantKey::new("shaders/hot.wgsl", BTreeSet::new());

    let original_handle = cache
        .get_or_compile(&key, gpu, &mut store)
        .expect("initial compile should succeed");

    let invalidated = cache.invalidate_file("shaders/hot.wgsl", &mut store);
    assert!(
        invalidated.contains(&original_handle),
        "invalidated list should include the original handle"
    );

    let recompiled_handle = cache
        .get_or_compile(&key, gpu, &mut store)
        .expect("recompile after invalidation should succeed");

    assert_ne!(
        original_handle, recompiled_handle,
        "recompiled variant should have a new handle after invalidation"
    );
}

// Test 8: clear_removes_all (GPU)
#[test]
fn clear_removes_all() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut store = ShaderModuleStore::new();

    let mut provider = InMemorySourceProvider::new();
    provider.insert("shaders/alpha.wgsl", VALID_WGSL);
    provider.insert("shaders/beta.wgsl", VALID_WGSL);

    let mut cache = ShaderVariantCache::new(Arc::new(provider));

    let key_a = VariantKey::new("shaders/alpha.wgsl", BTreeSet::new());
    let key_b = VariantKey::new("shaders/beta.wgsl", BTreeSet::new());

    let handle_a = cache
        .get_or_compile(&key_a, gpu, &mut store)
        .expect("alpha compile should succeed");
    let handle_b = cache
        .get_or_compile(&key_b, gpu, &mut store)
        .expect("beta compile should succeed");

    cache.clear(&mut store);

    let new_handle_a = cache
        .get_or_compile(&key_a, gpu, &mut store)
        .expect("alpha recompile after clear should succeed");
    let new_handle_b = cache
        .get_or_compile(&key_b, gpu, &mut store)
        .expect("beta recompile after clear should succeed");

    assert_ne!(
        handle_a, new_handle_a,
        "alpha should have a new handle after clear"
    );
    assert_ne!(
        handle_b, new_handle_b,
        "beta should have a new handle after clear"
    );
}

// Test 9: content_key_same_source_same_defines (pure, no GPU)
#[test]
fn content_key_same_source_same_defines() {
    let source = "fn main() {}";
    let defines_a: BTreeSet<String> = ["A".to_string()].into_iter().collect();
    let defines_b: BTreeSet<String> = ["A".to_string()].into_iter().collect();
    let ck_a = content_key(source, &defines_a);
    let ck_b = content_key(source, &defines_b);
    assert_eq!(
        ck_a, ck_b,
        "same source + same defines should produce same content key"
    );
}

// Test 10: content_key_different_defines (pure, no GPU)
#[test]
fn content_key_different_defines() {
    let source = "fn main() {}";
    let defines_a: BTreeSet<String> = ["A".to_string()].into_iter().collect();
    let defines_b: BTreeSet<String> = ["B".to_string()].into_iter().collect();
    let ck_a = content_key(source, &defines_a);
    let ck_b = content_key(source, &defines_b);
    assert_ne!(
        ck_a, ck_b,
        "same source + different defines should produce different content keys"
    );
}

// Test 11: content_key_different_source (pure, no GPU)
#[test]
fn content_key_different_source() {
    let defines: BTreeSet<String> = BTreeSet::new();
    let ck_a = content_key("fn a() {}", &defines);
    let ck_b = content_key("fn b() {}", &defines);
    assert_ne!(
        ck_a, ck_b,
        "different source + same defines should produce different content keys"
    );
}

// Test 12: content_key_define_order_independent (pure, no GPU)
#[test]
fn content_key_define_order_independent() {
    let source = "fn main() {}";
    let defines_ab: BTreeSet<String> = ["A".to_string(), "B".to_string()].into_iter().collect();
    let defines_ba: BTreeSet<String> = ["B".to_string(), "A".to_string()].into_iter().collect();
    let ck_ab = content_key(source, &defines_ab);
    let ck_ba = content_key(source, &defines_ba);
    assert_eq!(
        ck_ab, ck_ba,
        "define insertion order should not affect content key (BTreeSet sorts)"
    );
}

#[test]
fn drain_pending_invalidations_preserves_queue_capacity() {
    let provider = InMemorySourceProvider::new();
    let mut cache = ShaderVariantCache::new(Arc::new(provider));
    cache.pending_invalidations.reserve(4);
    let capacity = cache.pending_invalidations.capacity();

    cache.queue_invalidation("shaders/hot.wgsl".to_string());
    let invalidations = cache.drain_pending_invalidations();

    assert_eq!(invalidations, vec!["shaders/hot.wgsl"]);
    assert!(cache.pending_invalidations.is_empty());
    assert_eq!(cache.pending_invalidations.capacity(), capacity);
}
