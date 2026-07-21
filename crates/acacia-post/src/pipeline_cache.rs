//! Build-once caching for the hot post-processing pipelines.
//!
//! The SSAO, SSR, bloom, and color-grading features add passes to the render
//! graph every frame, and the render driver rebuilds + re-executes the whole
//! graph each `Phase::Render`. Previously each pass `create_shader_module`d and
//! built its pipeline *inside* its per-frame execute closure, re-translating
//! WGSL -> naga -> MSL on every frame. The post features bypassed the engine's
//! build-once pipeline resources that PBR/deferred/shadow use.
//!
//! [`PostPipelineCell`] gives each feature a small, thread-safe, build-once
//! slot: the first frame builds the shader module(s) + pipeline(s) and caches
//! them; every later frame does a cheap lock + key-compare + `Arc` clone and
//! reuses the exact same pipeline. The cache is keyed on the real pipeline
//! determinants (the `f16`/`f32` shader variant and the target color format), so
//! if a determinant ever changes the pipeline is rebuilt rather than silently
//! reused -- the retrieved pipeline is always identical to what the per-frame
//! path would have built.
//!
//! Each feature owns its cell behind an `Arc` and hands a clone to every execute
//! closure it registers (bloom registers three). Whichever closure runs first in
//! graph order performs the one-time build; the rest hit the warm cache.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use acacia_gpu::TextureFormat;

/// Process-wide counter of pipeline-bundle *builds* performed by
/// [`PostPipelineCell::get_or_build`] (incremented only on the cold build path,
/// never on a cache hit). Lets multi-frame tests assert that the hot post
/// pipelines are built once and reused rather than rebuilt every frame. The
/// increment is off the per-frame hot path, so it has no runtime cost.
pub static BUILD_COUNT: AtomicU64 = AtomicU64::new(0);

/// The pipeline-build determinants shared by the hot post features.
///
/// `supports_f16` selects the precision prelude (`enable f16; alias hf = f16`
/// vs `alias hf = f32`) and is constant per device. `target_format` is the color
/// attachment format a render pipeline writes (the session's HDR format for
/// bloom/color-grading); compute-only features that have no variable format pass
/// a fixed placeholder. Both are stable in normal operation, so the cache builds
/// exactly once; keying on them keeps the result correct if either changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PostPipelineKey {
    pub supports_f16: bool,
    pub target_format: TextureFormat,
}

impl PostPipelineKey {
    /// Key for a feature whose pipelines depend only on the `f16` variant
    /// (e.g. SSAO/SSR compute, whose storage formats are fixed in the shader).
    pub fn variant_only(supports_f16: bool) -> Self {
        Self {
            supports_f16,
            // Fixed placeholder: these features write to shader-fixed storage
            // formats, not a variable color attachment, so the format never
            // participates in their pipeline identity.
            target_format: TextureFormat::Rgba16Float,
        }
    }
}

/// A thread-safe, build-once cache slot for a feature's pipeline bundle `T`.
///
/// `T` holds the feature's shader module(s) and pipeline(s) (cheap `Arc` handles
/// in wgpu). The cell stores the bundle alongside the [`PostPipelineKey`] it was
/// built for; [`get_or_build`](Self::get_or_build) rebuilds only when the key
/// differs from the cached one.
pub struct PostPipelineCell<T> {
    slot: Mutex<Option<(PostPipelineKey, Arc<T>)>>,
}

impl<T> PostPipelineCell<T> {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            slot: Mutex::new(None),
        })
    }

    /// Return the cached bundle for `key`, building it once via `build` if the
    /// cache is empty or was built for a different key.
    ///
    /// The returned `Arc<T>` is cloned out under the lock so the caller can drop
    /// the guard before recording GPU commands.
    pub fn get_or_build(&self, key: PostPipelineKey, build: impl FnOnce() -> T) -> Arc<T> {
        let mut slot = self.slot.lock().expect("post pipeline cache poisoned");
        if let Some((cached_key, bundle)) = slot.as_ref() {
            if *cached_key == key {
                return Arc::clone(bundle);
            }
        }
        BUILD_COUNT.fetch_add(1, Ordering::Relaxed);
        let bundle = Arc::new(build());
        *slot = Some((key, Arc::clone(&bundle)));
        bundle
    }

    pub fn get_or_try_build<E>(
        &self,
        key: PostPipelineKey,
        build: impl FnOnce() -> Result<T, E>,
    ) -> Result<Arc<T>, E> {
        let mut slot = self.slot.lock().expect("post pipeline cache poisoned");
        if let Some((cached_key, bundle)) = slot.as_ref() {
            if *cached_key == key {
                return Ok(Arc::clone(bundle));
            }
        }
        let bundle = Arc::new(build()?);
        BUILD_COUNT.fetch_add(1, Ordering::Relaxed);
        *slot = Some((key, Arc::clone(&bundle)));
        Ok(bundle)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    #[test]
    fn builds_once_for_same_key() {
        let cell = PostPipelineCell::<u32>::new();
        let key = PostPipelineKey::variant_only(true);
        let builds = AtomicU32::new(0);

        for _ in 0..5 {
            let v = cell.get_or_build(key, || {
                builds.fetch_add(1, Ordering::Relaxed);
                42
            });
            assert_eq!(*v, 42);
        }
        assert_eq!(builds.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn rebuilds_when_key_changes() {
        let cell = PostPipelineCell::<bool>::new();
        let builds = AtomicU32::new(0);

        let _ = cell.get_or_build(PostPipelineKey::variant_only(false), || {
            builds.fetch_add(1, Ordering::Relaxed);
            false
        });
        let _ = cell.get_or_build(PostPipelineKey::variant_only(true), || {
            builds.fetch_add(1, Ordering::Relaxed);
            true
        });
        // A second call with the second key reuses it.
        let _ = cell.get_or_build(PostPipelineKey::variant_only(true), || {
            builds.fetch_add(1, Ordering::Relaxed);
            true
        });
        assert_eq!(builds.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn distinct_target_formats_are_distinct_keys() {
        let a = PostPipelineKey {
            supports_f16: true,
            target_format: TextureFormat::Rgba16Float,
        };
        let b = PostPipelineKey {
            supports_f16: true,
            target_format: TextureFormat::Rgba8Unorm,
        };
        assert_ne!(a, b);
    }
}
