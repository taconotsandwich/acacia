use super::*;

macro_rules! cached_pipeline {
    ($name:ident, $handle:ty, $variant:path) => {
        #[derive(Clone)]
        pub struct $name {
            inner: Arc<ObjectRef<$handle>>,
            destroyed: Arc<AtomicBool>,
        }
        impl $name {
            pub(crate) fn new(raw: $handle, owner: Arc<dyn RhiDevice>) -> Self {
                Self {
                    inner: ObjectRef::new(raw, owner, $variant, true),
                    destroyed: Arc::new(AtomicBool::new(false)),
                }
            }
            pub(crate) fn alias(&self) -> Self {
                Self {
                    inner: self.inner.clone(),
                    destroyed: Arc::new(AtomicBool::new(false)),
                }
            }
            pub(crate) fn raw(&self) -> $handle {
                if self.is_destroyed() {
                    <$handle>::PLACEHOLDER
                } else {
                    self.inner.raw
                }
            }
            pub fn destroy(&self) {
                self.destroyed.store(true, Ordering::Release);
            }
            pub(crate) fn is_destroyed(&self) -> bool {
                self.destroyed.load(Ordering::Acquire)
            }
        }
        impl std::fmt::Debug for $name {
            fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter
                    .debug_tuple(stringify!($name))
                    .field(&self.raw())
                    .finish()
            }
        }
        impl PartialEq for $name {
            fn eq(&self, other: &Self) -> bool {
                Arc::ptr_eq(&self.inner, &other.inner)
            }
        }
        impl Eq for $name {}
    };
}
cached_pipeline!(
    RenderPipeline,
    acacia_rhi::RenderPipelineHandle,
    ObjectHandle::RenderPipeline
);
cached_pipeline!(
    ComputePipeline,
    acacia_rhi::ComputePipelineHandle,
    ObjectHandle::ComputePipeline
);
