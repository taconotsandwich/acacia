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
    drained.append(source);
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
mod tests;
