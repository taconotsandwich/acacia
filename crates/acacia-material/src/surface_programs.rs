use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use acacia_gpu::{GpuBindGroupLayoutId, GpuDevice};
use acacia_shader::{ShaderError, ShaderLibrary};

#[derive(Clone, Copy)]
pub(crate) struct SurfaceProgram<'a> {
    pub name: &'a str,
    pub material: GpuBindGroupLayoutId,
    pub sampled_textures: u32,
}

#[derive(PartialEq, Eq)]
struct ProgramVariant {
    defines: BTreeSet<String>,
    package: [u8; 32],
    artifact: [u8; 32],
    interface: [u8; 32],
}

#[derive(PartialEq, Eq)]
struct ProgramKey {
    name: String,
    generation: Vec<ProgramVariant>,
    material_layout: GpuBindGroupLayoutId,
    sampled_textures: u32,
}

// A resource owns one target and fixed pass layouts. Its families add program
// generation and material layout; each family selects pass and variant requests.
pub(crate) struct SurfacePrograms<T>(Mutex<Vec<(ProgramKey, Arc<T>)>>);

impl<T> Default for SurfacePrograms<T> {
    fn default() -> Self {
        Self(Mutex::new(Vec::new()))
    }
}

impl<T> SurfacePrograms<T> {
    pub fn get_or_build(
        &self,
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        program: &str,
        material_layout: GpuBindGroupLayoutId,
        sampled_textures: u32,
        build: impl FnOnce() -> Result<T, ShaderError>,
    ) -> Result<Arc<T>, ShaderError> {
        let generation = shaders
            .iter()
            .filter(|(key, _)| key.shader == program)
            .map(|(key, package)| {
                let artifact = package.artifact(gpu.backend().id).ok_or_else(|| {
                    acacia_gpu::GpuError::ShaderCompilation(format!(
                        "surface program '{program}' has no artifact for '{}'",
                        gpu.backend().name
                    ))
                })?;
                Ok(ProgramVariant {
                    defines: key.defines.clone(),
                    package: artifact.package_digest,
                    artifact: artifact.artifact_digest,
                    interface: artifact.interface_digest,
                })
            })
            .collect::<Result<Vec<_>, ShaderError>>()?;
        let key = ProgramKey {
            name: program.to_owned(),
            generation,
            material_layout,
            sampled_textures,
        };
        let mut families = self.0.lock().expect("surface program cache poisoned");
        if let Some((_, family)) = families.iter().find(|(cached, _)| *cached == key) {
            return Ok(family.clone());
        }
        let family = Arc::new(build()?);
        // A reload replaces only this program's requests. Callers retaining a
        // family keep that snapshot; native invalidation still retires its GPU work.
        families.retain(|(cached, _)| cached.name != key.name || cached.generation == key.generation);
        families.push((key, family.clone()));
        Ok(family)
    }
}

#[cfg(test)]
#[path = "tests/surface_programs/mod.rs"]
mod tests;
