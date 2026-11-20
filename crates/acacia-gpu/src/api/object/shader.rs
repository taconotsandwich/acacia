use super::*;
use crate::api::ShaderStage;
use acacia_rhi::{PipelineConstantType, ShaderEntryPointId};
use std::collections::BTreeMap;
use std::sync::Weak;

#[derive(Clone)]
pub struct ShaderModule {
    pub(crate) identity: ([u8; 32], [u8; 32], [u8; 32]),
    inner: Arc<ObjectRef<acacia_rhi::ShaderHandle>>,
    destroyed: Arc<AtomicBool>,
    pub(crate) entries: Arc<BTreeMap<(ShaderStage, String), ShaderEntryPointId>>,
    pub(crate) overrides: Arc<BTreeMap<String, (u32, PipelineConstantType)>>,
}

impl ShaderModule {
    pub(crate) fn new(
        raw: acacia_rhi::ShaderHandle,
        owner: Arc<dyn RhiDevice>,
        entries: BTreeMap<(ShaderStage, String), ShaderEntryPointId>,
        overrides: BTreeMap<String, (u32, PipelineConstantType)>,
        identity: ([u8; 32], [u8; 32], [u8; 32]),
    ) -> Self {
        Self {
            inner: ObjectRef::new(raw, owner, ObjectHandle::Shader, true),
            identity,
            destroyed: Arc::new(AtomicBool::new(false)),
            entries: Arc::new(entries),
            overrides: Arc::new(overrides),
        }
    }

    pub(crate) fn entry(
        &self,
        stage: ShaderStage,
        name: Option<&str>,
    ) -> Result<ShaderEntryPointId, String> {
        if let Some(name) = name {
            return self
                .entries
                .get(&(stage, name.to_string()))
                .copied()
                .ok_or_else(|| format!("shader has no {stage:?} entry point named '{name}'"));
        }
        let mut matching = self
            .entries
            .iter()
            .filter(|((entry_stage, _), _)| *entry_stage == stage)
            .map(|(_, id)| *id);
        let first = matching
            .next()
            .ok_or_else(|| format!("shader has no {stage:?} entry point"))?;
        if matching.next().is_some() {
            return Err(format!(
                "shader has more than one {stage:?} entry point; select one by name"
            ));
        }
        Ok(first)
    }

    pub fn destroy(&self) {
        self.destroyed.store(true, Ordering::Release);
    }

    pub(crate) fn raw(&self) -> acacia_rhi::ShaderHandle {
        if self.destroyed.load(Ordering::Acquire) {
            acacia_rhi::ShaderHandle::PLACEHOLDER
        } else {
            self.inner.raw
        }
    }
}

impl std::fmt::Debug for ShaderModule {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ShaderModule")
            .field("raw", &self.inner.raw)
            .field("entries", &self.entries)
            .field("overrides", &self.overrides)
            .finish()
    }
}

impl ShaderModule {
    pub(crate) fn on_device(&self, gpu: &crate::GpuDevice) -> bool {
        !self.destroyed.load(Ordering::Acquire) && Arc::ptr_eq(&self.inner.owner, gpu.raw_device())
    }
}

pub(crate) struct WeakShaderModule {
    inner: Weak<ObjectRef<acacia_rhi::ShaderHandle>>,
    entries: Weak<BTreeMap<(ShaderStage, String), ShaderEntryPointId>>,
    overrides: Weak<BTreeMap<String, (u32, PipelineConstantType)>>,
    identity: ([u8; 32], [u8; 32], [u8; 32]),
}

impl ShaderModule {
    pub(crate) fn downgrade(&self) -> WeakShaderModule {
        WeakShaderModule {
            inner: Arc::downgrade(&self.inner),
            entries: Arc::downgrade(&self.entries),
            overrides: Arc::downgrade(&self.overrides),
            identity: self.identity,
        }
    }
}

impl WeakShaderModule {
    pub(crate) fn upgrade(&self) -> Option<ShaderModule> {
        Some(ShaderModule {
            inner: self.inner.upgrade()?,
            destroyed: Arc::new(AtomicBool::new(false)),
            entries: self.entries.upgrade()?,
            overrides: self.overrides.upgrade()?,
            identity: self.identity,
        })
    }

    pub(crate) fn is_live(&self) -> bool {
        self.inner.strong_count() != 0
    }
}
