use super::*;
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct ShaderModules {
    pub entries: Vec<(ShaderIdentity, api::WeakShaderModule)>,
    pub builds: u64,
    pub hits: u64,
}

impl PipelineCache {
    pub(crate) fn create_shader(
        &self,
        gpu: &GpuDevice,
        descriptor: &api::ShaderModuleDescriptor<'_>,
    ) -> Result<api::ShaderModule, GpuError> {
        let mut artifact = descriptor
            .package
            .artifact(gpu.backend().id)
            .cloned()
            .ok_or_else(|| {
                GpuError::ShaderCompilation(format!(
                    "shader package has no artifact for linked backend '{}'",
                    gpu.backend().name
                ))
            })?;
        if descriptor.label.is_some() {
            artifact.label = descriptor.label.map(str::to_string);
        }
        let identity = (
            artifact.package_digest,
            artifact.artifact_digest,
            artifact.interface_digest,
        );
        let shaders = self
            .bind(gpu)?
            .lock()
            .expect("pipeline cache poisoned")
            .shaders
            .clone();
        let mut data = shaders.lock().expect("shader cache poisoned");
        data.entries.retain(|(_, module)| module.is_live());
        if let Some(module) = data
            .entries
            .iter()
            .find(|(key, _)| *key == identity)
            .and_then(|(_, module)| module.upgrade())
        {
            data.hits += 1;
            return Ok(module);
        }
        let raw = gpu.checked(gpu.raw_device().create_shader(&artifact))?;
        let entries = descriptor
            .package
            .entries()
            .iter()
            .map(|entry| ((entry.stage, entry.name.clone()), entry.id))
            .collect::<BTreeMap<_, _>>();
        let overrides = descriptor
            .package
            .overrides()
            .iter()
            .map(|value| (value.name.clone(), (value.id, value.ty)))
            .collect::<BTreeMap<_, _>>();
        let module =
            api::ShaderModule::new(raw, gpu.raw_device().clone(), entries, overrides, identity);
        data.builds += 1;
        data.entries.push((identity, module.downgrade()));
        Ok(module)
    }
}
