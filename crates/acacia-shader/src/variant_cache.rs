use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use acacia_ecs::Resource;
use acacia_gpu::{GpuDevice, GpuShaderModuleId, PipelineCache, ShaderArtifactPackage, ShaderModuleStore};

use crate::error::ShaderError;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VariantKey {
    pub shader: String,
    pub defines: BTreeSet<String>,
}

impl VariantKey {
    pub fn new(shader: impl Into<String>, defines: BTreeSet<String>) -> Self {
        Self {
            shader: shader.into(),
            defines,
        }
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ShaderLibraryError {
    #[error("duplicate baked shader variant '{shader}' [{defines}]")]
    DuplicateVariant { shader: String, defines: String },
}

#[derive(Default)]
pub struct ShaderLibrary {
    packages: BTreeMap<VariantKey, ShaderArtifactPackage>,
}

impl Resource for ShaderLibrary {}

impl ShaderLibrary {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_packages(
        packages: impl IntoIterator<Item = (VariantKey, ShaderArtifactPackage)>,
    ) -> Result<Self, ShaderLibraryError> {
        let mut library = Self::new();
        for (key, package) in packages {
            library.insert(key, package)?;
        }
        Ok(library)
    }

    pub fn insert(&mut self, key: VariantKey, package: ShaderArtifactPackage) -> Result<(), ShaderLibraryError> {
        if self.packages.contains_key(&key) {
            return Err(ShaderLibraryError::DuplicateVariant {
                shader: key.shader,
                defines: display_defines(&key.defines),
            });
        }
        self.packages.insert(key, package);
        Ok(())
    }

    /// Add every variant from `other` into `self`.
    ///
    /// Rejects any variant key already present in `self` with
    /// [`ShaderLibraryError::DuplicateVariant`] without modifying `self`.
    pub fn merge_from(&mut self, other: &ShaderLibrary) -> Result<(), ShaderLibraryError> {
        for key in other.packages.keys() {
            if self.packages.contains_key(key) {
                return Err(ShaderLibraryError::DuplicateVariant {
                    shader: key.shader.clone(),
                    defines: display_defines(&key.defines),
                });
            }
        }
        for (key, package) in &other.packages {
            self.packages.insert(key.clone(), package.clone());
        }
        Ok(())
    }

    pub fn package(&self, key: &VariantKey) -> Result<&ShaderArtifactPackage, ShaderError> {
        self.packages.get(key).ok_or_else(|| ShaderError::PackageNotFound {
            shader: key.shader.clone(),
            defines: display_defines(&key.defines),
        })
    }

    pub fn len(&self) -> usize {
        self.packages.len()
    }

    pub fn is_empty(&self) -> bool {
        self.packages.is_empty()
    }

    pub fn iter(&self) -> impl ExactSizeIterator<Item = (&VariantKey, &ShaderArtifactPackage)> {
        self.packages.iter()
    }
}

pub struct ShaderVariantCache {
    library: Arc<ShaderLibrary>,
    entries: HashMap<VariantKey, GpuShaderModuleId>,
}

impl Resource for ShaderVariantCache {}

impl ShaderVariantCache {
    pub fn new(library: Arc<ShaderLibrary>) -> Self {
        Self {
            library,
            entries: HashMap::new(),
        }
    }

    pub fn get_or_create(
        &mut self,
        key: &VariantKey,
        gpu: &GpuDevice,
        store: &mut ShaderModuleStore,
    ) -> Result<GpuShaderModuleId, ShaderError> {
        if let Some(&handle) = self.entries.get(key) {
            if store.get(handle).is_ok() {
                return Ok(handle);
            }
            self.entries.remove(key);
        }

        let package = self.library.package(key)?;
        let handle = store.create(gpu, &key.shader, package).map_err(ShaderError::Gpu)?;
        self.entries.insert(key.clone(), handle);
        Ok(handle)
    }

    pub fn clear(&mut self, store: &mut ShaderModuleStore, pipelines: &mut PipelineCache) {
        let handles = self.entries.drain().map(|(_, handle)| handle).collect::<Vec<_>>();
        pipelines.invalidate_shader(&handles, store);
        for handle in handles {
            let _ = store.destroy(handle);
        }
    }

    /// Swap the shader library, invalidating cached entries whose baked package
    /// changed or disappeared. With a `store` their GPU modules are destroyed,
    /// and with `pipelines` as well every pipeline using those modules is
    /// retired. Unchanged variants keep their cached module handles.
    pub fn replace_library(
        &mut self,
        library: Arc<ShaderLibrary>,
        store: Option<&mut ShaderModuleStore>,
        pipelines: Option<&mut PipelineCache>,
    ) {
        if Arc::ptr_eq(&self.library, &library) {
            return;
        }
        let previous = std::mem::replace(&mut self.library, library);
        let mut retired = Vec::new();
        self.entries.retain(|key, &mut handle| {
            let unchanged = matches!(
                (previous.package(key), self.library.package(key)),
                (Ok(old), Ok(new)) if old == new
            );
            if !unchanged {
                retired.push(handle);
            }
            unchanged
        });
        let Some(store) = store else {
            return;
        };
        if let Some(pipelines) = pipelines {
            pipelines.invalidate_shader(&retired, store);
        }
        for handle in retired {
            let _ = store.destroy(handle);
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn library(&self) -> &Arc<ShaderLibrary> {
        &self.library
    }
}

fn display_defines(defines: &BTreeSet<String>) -> String {
    defines.iter().map(String::as_str).collect::<Vec<_>>().join(",")
}

#[cfg(test)]
#[path = "tests/variant_cache/mod.rs"]
mod tests;
