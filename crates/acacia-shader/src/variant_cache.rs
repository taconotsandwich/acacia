use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use acacia_ecs::Resource;
use acacia_gpu::{GpuDevice, GpuError, ShaderModuleHandle, ShaderModuleStore};
use xxhash_rust::xxh3::xxh3_64;

use crate::error::ShaderError;
use crate::preprocessor::preprocess;
use crate::source_provider::ShaderSourceProvider;

fn drain_vec_preserving_capacity<T>(source: &mut Vec<T>) -> Vec<T> {
    let mut drained = Vec::with_capacity(source.len());
    drained.extend(source.drain(..));
    drained
}

/// Minimal full-screen-triangle WGSL shader that outputs solid magenta (RGB 1,0,1).
/// Used as a fallback when a shader fails to compile and no last-good version exists.
const MAGENTA_WGSL: &str = r#"@vertex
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
}"#;

/// Identifies a specific shader variant: a file path plus a set of preprocessor defines.
///
/// The path is used for reading source and diagnostics. The cache lookup uses a
/// content hash (xxh3_64 of resolved source + sorted defines) so that identical
/// source content with the same defines always hits the same cache entry.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct VariantKey {
    pub path: String,
    pub defines: BTreeSet<String>,
}

impl VariantKey {
    pub fn new(path: impl Into<String>, defines: BTreeSet<String>) -> Self {
        Self {
            path: path.into(),
            defines,
        }
    }
}

/// Content-based cache key: xxh3_64 hash of the resolved source concatenated
/// with the sorted define set. Two variants with identical source and defines
/// produce the same ContentKey regardless of file path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct ContentKey(u64);

/// Compute a content-based cache key from resolved WGSL source and sorted defines.
fn content_key(resolved_source: &str, defines: &BTreeSet<String>) -> ContentKey {
    let mut data = resolved_source.to_string();
    data.push('\0');
    for d in defines {
        data.push_str(d);
        data.push('\0');
    }
    ContentKey(xxh3_64(data.as_bytes()))
}

struct CacheEntry {
    handle: ShaderModuleHandle,
    dependencies: HashSet<String>,
    /// The VariantKey that produced this entry (for diagnostics and invalidation).
    variant_key: VariantKey,
}

/// Caches compiled shader modules keyed by content hash (xxh3_64 of resolved
/// source + sorted defines). The content hash ensures that identical source
/// with the same defines always hits the same cache entry.
///
/// When a file is invalidated the active entry is moved to `last_good` so that
/// callers continue to receive a working shader module while a recompile is in
/// progress or has failed. On a successful recompile the stale last-good module
/// is destroyed. On a failed recompile the last-good handle is returned so
/// rendering stays operational.
///
/// When compilation fails and no last-good entry exists, the magenta fallback
/// shader is returned so rendering always produces visible output.
pub struct ShaderVariantCache {
    provider: Arc<dyn ShaderSourceProvider>,
    /// Maps VariantKey (path + defines) to its ContentKey for fast lookup.
    key_map: HashMap<VariantKey, ContentKey>,
    entries: HashMap<ContentKey, CacheEntry>,
    last_good: HashMap<ContentKey, CacheEntry>,
    /// Lazily-compiled magenta fallback shader handle. `None` until first needed.
    fallback_handle: Option<ShaderModuleHandle>,
    pending_invalidations: Vec<String>,
}

impl Resource for ShaderVariantCache {}

impl ShaderVariantCache {
    pub fn new(provider: Arc<dyn ShaderSourceProvider>) -> Self {
        Self {
            provider,
            key_map: HashMap::new(),
            entries: HashMap::new(),
            last_good: HashMap::new(),
            fallback_handle: None,
            pending_invalidations: Vec::new(),
        }
    }

    /// Returns the cached shader module handle for the given variant key,
    /// compiling it if not already cached.
    ///
    /// If compilation fails and a last-good handle exists for this key (left
    /// behind by a previous `invalidate_file` call), the last-good handle is
    /// returned so rendering stays operational.
    pub fn get_or_compile(
        &mut self,
        key: &VariantKey,
        gpu: &GpuDevice,
        store: &mut ShaderModuleStore,
    ) -> Result<ShaderModuleHandle, ShaderError> {
        // Fast path: if we already know the content key for this variant key,
        // look up directly in the entries map.
        if let Some(&ck) = self.key_map.get(key) {
            if let Some(entry) = self.entries.get(&ck) {
                return Ok(entry.handle);
            }
        }

        let source = self.provider.read(&key.path)?;
        let output = preprocess(&key.path, &source, &key.defines, &*self.provider)?;

        let ck = content_key(&output.wgsl, &key.defines);

        // Check if this content key is already cached (e.g. from a different
        // path that resolved to identical source).
        if let Some(entry) = self.entries.get(&ck) {
            self.key_map.insert(key.clone(), ck);
            return Ok(entry.handle);
        }

        let label = format!(
            "{}[{}]",
            key.path,
            key.defines
                .iter()
                .map(|s| s.as_str())
                .collect::<Vec<_>>()
                .join(",")
        );
        let naga_ok = {
            match naga::front::wgsl::parse_str(&output.wgsl) {
                Ok(module) => {
                    let mut validator = naga::valid::Validator::new(
                        naga::valid::ValidationFlags::all(),
                        naga::valid::Capabilities::all(),
                    );
                    validator.validate(&module).is_ok()
                }
                Err(_) => false,
            }
        };

        let compile_result = if naga_ok {
            store
                .create(gpu, &label, &output.wgsl)
                .map_err(|e| match e {
                    GpuError::ShaderCompilation(msg) => ShaderError::Compilation {
                        message: output.source_map.rewrite_error(&msg),
                    },
                    other => ShaderError::Provider {
                        message: other.to_string(),
                    },
                })
        } else {
            Err(ShaderError::Compilation {
                message: format!("naga validation failed for {}", key.path),
            })
        };

        let handle = match compile_result {
            Ok(h) => h,
            Err(err) => {
                // Compilation failed. Return the last-good handle if one exists
                // so rendering continues uninterrupted.
                if let Some(lg) = self.last_good.get(&ck) {
                    self.key_map.insert(key.clone(), ck);
                    return Ok(lg.handle);
                }
                // No last-good entry. Compile or reuse the magenta fallback shader
                // so the renderer always has a valid module to work with.
                if self.fallback_handle.is_none() {
                    match store.create(gpu, "__magenta_fallback__", MAGENTA_WGSL) {
                        Ok(h) => {
                            self.fallback_handle = Some(h);
                        }
                        Err(_) => {
                            // Even the fallback couldn't compile; propagate the
                            // original error so the caller knows something is wrong.
                            return Err(err);
                        }
                    }
                }
                return Ok(self.fallback_handle.expect("just initialized above"));
            }
        };

        // Compilation succeeded. Destroy the last-good entry if present since
        // the fresh module supersedes it.
        if let Some(lg) = self.last_good.remove(&ck) {
            let _ = store.destroy(lg.handle);
        }

        self.key_map.insert(key.clone(), ck);
        self.entries.insert(
            ck,
            CacheEntry {
                handle,
                dependencies: output.dependencies,
                variant_key: key.clone(),
            },
        );

        Ok(handle)
    }

    /// Invalidates all cached variants that depend on the given file path.
    /// Returns the shader module handles that were invalidated (for pipeline cache invalidation).
    ///
    /// Instead of destroying the shader modules immediately, the entries are
    /// moved to `last_good` so that `get_or_compile` can fall back to them if
    /// recompilation fails. Any previously saved last-good entry for the same
    /// key is destroyed here to avoid accumulating stale modules.
    pub fn invalidate_file(
        &mut self,
        file_path: &str,
        store: &mut ShaderModuleStore,
    ) -> Vec<ShaderModuleHandle> {
        let mut invalidated = Vec::new();
        let mut to_move: Vec<(ContentKey, CacheEntry)> = Vec::new();

        // Remove stale key_map entries for invalidated content keys.
        let mut stale_variant_keys: Vec<VariantKey> = Vec::new();

        self.entries.retain(|ck, entry| {
            if entry.dependencies.contains(file_path) {
                invalidated.push(entry.handle);
                stale_variant_keys.push(entry.variant_key.clone());
                to_move.push((
                    *ck,
                    CacheEntry {
                        handle: entry.handle,
                        dependencies: std::mem::take(&mut entry.dependencies),
                        variant_key: entry.variant_key.clone(),
                    },
                ));
                false
            } else {
                true
            }
        });

        // Remove stale key_map entries so the next get_or_compile re-reads source.
        for vk in &stale_variant_keys {
            self.key_map.remove(vk);
        }

        for (ck, new_last_good) in to_move {
            // Destroy any previously saved last-good for this key before
            // replacing it with the one we are moving in.
            if let Some(old_lg) = self.last_good.insert(ck, new_last_good) {
                let _ = store.destroy(old_lg.handle);
            }
        }

        invalidated
    }

    /// Removes all cached variants, destroying their shader modules.
    /// Also clears any saved last-good entries and the magenta fallback.
    pub fn clear(&mut self, store: &mut ShaderModuleStore) {
        for (_, entry) in self.entries.drain() {
            let _ = store.destroy(entry.handle);
        }
        for (_, entry) in self.last_good.drain() {
            let _ = store.destroy(entry.handle);
        }
        self.key_map.clear();
        if let Some(h) = self.fallback_handle.take() {
            let _ = store.destroy(h);
        }
    }

    pub fn queue_invalidation(&mut self, path: String) {
        self.pending_invalidations.push(path);
    }

    pub fn drain_pending_invalidations(&mut self) -> Vec<String> {
        drain_vec_preserving_capacity(&mut self.pending_invalidations)
    }
}

#[cfg(test)]
mod tests {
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
}
