use acacia_rhi::{GraphicsFeatures, ShaderAbi};
use serde::{Deserialize, Serialize};

use super::{AshAbiError, VulkanEntryPointExtension};
use crate::{ShaderBindingArray, ShaderBindingKey, ShaderBindingType, VulkanEntryReflection};

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct VulkanShaderReflection {
    pub payload_digest: [u8; 32],
    pub required_features: GraphicsFeatures,
    pub requires_sample_rate_shading: bool,
    /// Same canonical entry order as the common shader ABI.
    pub entries: Vec<VulkanEntryReflection>,
}

impl VulkanShaderReflection {
    pub(super) fn validate(
        &self,
        shader: &ShaderAbi<VulkanEntryPointExtension>,
    ) -> Result<(), AshAbiError> {
        if self.payload_digest == [0; 32] || self.entries.len() != shader.entry_points.len() {
            return Err(AshAbiError::new(
                "Vulkan reflection has no payload digest or mismatched entry count",
            ));
        }
        if !GraphicsFeatures::all().contains(self.required_features) {
            return Err(AshAbiError::new(
                "Vulkan reflection requires unknown graphics features",
            ));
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
                return Err(AshAbiError::new(
                    "Vulkan reflection bindings differ from the ABI map",
                ));
            }
            for binding in &reflection.bindings {
                if matches!(binding.array, ShaderBindingArray::Fixed(0)) {
                    return Err(AshAbiError::new(
                        "Vulkan reflection has an empty binding array",
                    ));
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
                let requirement =
                    entry
                        .extension
                        .buffer_binding_requirements
                        .iter()
                        .find(|required| {
                            required.group == mapping.group && required.binding == mapping.binding
                        });
                match (binding.ty, requirement) {
                    (ShaderBindingType::Buffer { minimum_size, .. }, Some(required))
                        if minimum_size == required.minimum_size => {}
                    (ShaderBindingType::Buffer { .. }, _) | (_, Some(_)) => {
                        return Err(AshAbiError::new(
                            "Vulkan reflection buffer size differs from the ABI",
                        ));
                    }
                    _ => {}
                }
            }
            if reflection
                .sampling_pairs
                .windows(2)
                .any(|pair| pair[0] >= pair[1])
            {
                return Err(AshAbiError::new("Vulkan sampling pairs are not canonical"));
            }
            for pair in &reflection.sampling_pairs {
                let binding_type = |key| {
                    reflection
                        .bindings
                        .iter()
                        .find(|binding| binding.key == key)
                        .map(|binding| binding.ty)
                };
                if !matches!(
                    binding_type(pair.texture),
                    Some(ShaderBindingType::Texture { .. })
                ) || !matches!(
                    binding_type(pair.sampler),
                    Some(ShaderBindingType::Sampler { .. })
                ) {
                    return Err(AshAbiError::new(
                        "Vulkan sampling pair references invalid bindings",
                    ));
                }
            }
            for locations in [&reflection.interface.inputs, &reflection.interface.outputs] {
                if locations.windows(2).any(|pair| {
                    (pair[0].location, pair[0].blend_src) >= (pair[1].location, pair[1].blend_src)
                }) || locations.iter().any(|location| {
                    !(1..=4).contains(&location.ty.components)
                        || !matches!(location.ty.scalar.width, 2 | 4 | 8)
                        || location.blend_src.is_some_and(|source| source > 1)
                }) {
                    return Err(AshAbiError::new(
                        "Vulkan reflected stage locations are invalid",
                    ));
                }
            }
        }
        Ok(())
    }
}
