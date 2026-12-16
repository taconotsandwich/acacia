use acacia_rhi::{GraphicsFeatures, ShaderAbi};
use serde::{Deserialize, Serialize};

use super::{AshAbiError, VulkanEntryPointExtension};
use acacia_rhi::{ShaderBindingArray, ShaderBindingType};

use crate::{ShaderBindingKey, VulkanEntryReflection};

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct VulkanShaderReflection {
    pub payload_digest: [u8; 32],
    pub required_features: GraphicsFeatures,
    pub requires_sample_rate_shading: bool,
    /// Same canonical entry order as the common shader ABI.
    pub entries: Vec<VulkanEntryReflection>,
}

impl VulkanShaderReflection {
    pub(super) fn validate(&self, shader: &ShaderAbi<VulkanEntryPointExtension>) -> Result<(), AshAbiError> {
        if self.payload_digest == [0; 32] {
            return Err(AshAbiError::ZeroReflectionPayloadDigest);
        }
        if self.entries.len() != shader.entry_points.len() {
            return Err(AshAbiError::ReflectionEntryCountMismatch {
                reflection_entries: self.entries.len(),
                shader_entries: shader.entry_points.len(),
            });
        }
        if !GraphicsFeatures::all().contains(self.required_features) {
            return Err(AshAbiError::UnknownRequiredGraphicsFeatures {
                features: self.required_features,
            });
        }
        for (entry, reflection) in shader.entry_points.iter().zip(&self.entries) {
            let mut mapped = entry
                .extension
                .bindings
                .iter()
                .map(|binding| ShaderBindingKey {
                    descriptor_set: binding.descriptor_set,
                    binding: binding.descriptor_binding,
                })
                .collect::<Vec<_>>();
            mapped.sort_unstable();
            if !mapped
                .iter()
                .copied()
                .eq(reflection.bindings.iter().map(|binding| binding.key))
            {
                return Err(AshAbiError::ReflectionBindingsMismatch { entry: entry.id });
            }
            for binding in &reflection.bindings {
                if matches!(binding.array, ShaderBindingArray::Fixed(0)) {
                    return Err(AshAbiError::EmptyReflectionBindingArray {
                        entry: entry.id,
                        key: binding.key,
                    });
                }
                let mapping = entry
                    .extension
                    .bindings
                    .iter()
                    .find(|mapping| {
                        mapping.descriptor_set == binding.key.descriptor_set
                            && mapping.descriptor_binding == binding.key.binding
                    })
                    .expect("reflected binding is mapped");
                let requirement = entry
                    .extension
                    .buffer_binding_requirements
                    .iter()
                    .find(|required| required.group == mapping.group && required.binding == mapping.binding);
                match (binding.ty, requirement) {
                    (ShaderBindingType::Buffer { minimum_size, .. }, Some(required))
                        if minimum_size == required.minimum_size => {}
                    (ShaderBindingType::Buffer { minimum_size, .. }, other) => {
                        return Err(AshAbiError::ReflectionBufferRequirementMismatch {
                            entry: entry.id,
                            key: binding.key,
                            reflected_minimum_size: Some(minimum_size),
                            abi_minimum_size: other.map(|required| required.minimum_size),
                        });
                    }
                    (_, Some(required)) => {
                        return Err(AshAbiError::ReflectionBufferRequirementMismatch {
                            entry: entry.id,
                            key: binding.key,
                            reflected_minimum_size: None,
                            abi_minimum_size: Some(required.minimum_size),
                        });
                    }
                    _ => {}
                }
            }
            if reflection.sampling_pairs.windows(2).any(|pair| pair[0] >= pair[1]) {
                return Err(AshAbiError::SamplingPairsNotCanonicalOrder { entry: entry.id });
            }
            for pair in &reflection.sampling_pairs {
                let binding_type = |key| {
                    reflection
                        .bindings
                        .iter()
                        .find(|binding| binding.key == key)
                        .map(|binding| binding.ty)
                };
                if !matches!(binding_type(pair.texture), Some(ShaderBindingType::Texture { .. }))
                    || !matches!(binding_type(pair.sampler), Some(ShaderBindingType::Sampler { .. }))
                {
                    return Err(AshAbiError::InvalidSamplingPairBindings {
                        entry: entry.id,
                        texture: pair.texture,
                        sampler: pair.sampler,
                    });
                }
            }
            for (kind, locations) in [
                ("input", &reflection.interface.inputs),
                ("output", &reflection.interface.outputs),
            ] {
                for pair in locations.windows(2) {
                    let previous = (pair[0].location, pair[0].blend_src);
                    let current = (pair[1].location, pair[1].blend_src);
                    if previous >= current {
                        return Err(AshAbiError::StageLocationsNotCanonicalOrder {
                            entry: entry.id,
                            kind,
                            previous,
                            current,
                        });
                    }
                }
                for location in locations {
                    if !(1..=4).contains(&location.ty.components)
                        || !matches!(location.ty.scalar.width, 2 | 4 | 8)
                        || location.blend_src.is_some_and(|source| source > 1)
                    {
                        return Err(AshAbiError::InvalidStageLocation {
                            entry: entry.id,
                            kind,
                            location: location.location,
                            components: location.ty.components,
                            scalar_width: location.ty.scalar.width,
                            blend_src: location.blend_src,
                        });
                    }
                }
            }
        }
        Ok(())
    }
}
