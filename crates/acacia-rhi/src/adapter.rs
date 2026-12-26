use acacia_core::{DevicePreference, SoftwareAdapterPolicy};
use bitflags::bitflags;
use serde::{Deserialize, Serialize};

use crate::resource::TextureFormatCapabilities;

/// Stable numeric identity of a graphics backend.
///
/// Each [`RhiBackendFactory`](crate::RhiBackendFactory) publishes its
/// `BackendId`, and adapters and compiled shader artifacts carry it.
/// `GraphicsConfig::backend` selects among the backends linked into the build
/// (the desktop native backend, wgpu elsewhere, or either when
/// `wgpu-alternative` links both).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(transparent)]
pub struct BackendId(u64);

impl BackendId {
    pub const WGPU: Self = Self(u64::from_be_bytes(*b"WGPU\0\0\0\0"));
    pub const METAL: Self = Self(u64::from_be_bytes(*b"METAL\0\0\0"));
    /// Names the graphics API, not the crate that speaks it: an artifact tagged
    /// this way is SPIR-V for Vulkan, whoever loads it.
    pub const VULKAN: Self = Self(u64::from_be_bytes(*b"VULKAN\0\0"));

    #[must_use]
    pub const fn new(value: u64) -> Option<Self> {
        if value == 0 { None } else { Some(Self(value)) }
    }

    #[must_use]
    pub const fn value(self) -> u64 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceClass {
    Integrated,
    Discrete,
    External,
    Virtual,
    Software,
    Other,
    Unknown,
}

/// Describes the relationship between an adapter's CPU and GPU address spaces.
///
/// This is a descriptive fact about the adapter, not an allocation instruction. Core validation
/// must not branch on it to decide resource placement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AddressSpace {
    /// The CPU and GPU use a unified address space.
    Unified,
    /// The CPU and GPU use separate address spaces.
    Separate,
    /// The adapter exposes a mixture of unified and separate address spaces.
    Mixed,
    /// The relationship between the CPU and GPU address spaces is unknown.
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PowerClass {
    Efficiency,
    Balanced,
    Performance,
    Variable,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FactQuality {
    Exact,
    Estimated,
    Inferred,
    Unavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "quality", content = "value", rename_all = "snake_case")]
pub enum Fact<T> {
    Exact(T),
    Estimated(T),
    Inferred(T),
    Unavailable,
}

impl<T> Fact<T> {
    #[must_use]
    pub const fn exact(value: T) -> Self {
        Self::Exact(value)
    }

    #[must_use]
    pub const fn estimated(value: T) -> Self {
        Self::Estimated(value)
    }

    #[must_use]
    pub const fn inferred(value: T) -> Self {
        Self::Inferred(value)
    }

    #[must_use]
    pub const fn unavailable() -> Self {
        Self::Unavailable
    }

    #[must_use]
    pub const fn value(&self) -> Option<&T> {
        match self {
            Self::Exact(value) | Self::Estimated(value) | Self::Inferred(value) => Some(value),
            Self::Unavailable => None,
        }
    }

    #[must_use]
    pub const fn quality(&self) -> FactQuality {
        match self {
            Self::Exact(_) => FactQuality::Exact,
            Self::Estimated(_) => FactQuality::Estimated,
            Self::Inferred(_) => FactQuality::Inferred,
            Self::Unavailable => FactQuality::Unavailable,
        }
    }
}

bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
    pub struct MemoryPropertyFlags: u16 {
        const DEVICE_LOCAL = 1 << 0;
        const HOST_VISIBLE = 1 << 1;
        const HOST_COHERENT = 1 << 2;
        const HOST_CACHED = 1 << 3;
        const LAZILY_ALLOCATED = 1 << 4;
    }
}

bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
    pub struct QueueCapabilities: u8 {
        const GRAPHICS = 1 << 0;
        const COMPUTE = 1 << 1;
        const TRANSFER = 1 << 2;
        const PRESENT = 1 << 3;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VideoDecodeProfile {
    Av1Main8Bit420,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueueInfo {
    pub family_index: u32,
    pub queue_count: u32,
    pub capabilities: QueueCapabilities,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryHeapInfo {
    pub index: u32,
    pub properties: MemoryPropertyFlags,
    pub budget_bytes: Fact<u64>,
    pub used_bytes: Fact<u64>,
}

bitflags! {
    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
    pub struct GraphicsFeatures: u64 {
        const TIMESTAMP_QUERY = 1 << 0;
        const TIMESTAMP_QUERY_INSIDE_ENCODERS = 1 << 1;
        const MULTIVIEW = 1 << 2;
        const INDIRECT_FIRST_INSTANCE = 1 << 3;
        const MULTI_DRAW_INDIRECT = 1 << 4;
        const MULTI_DRAW_INDIRECT_COUNT = 1 << 5;
        const TEXTURE_BINDING_ARRAY = 1 << 6;
        const BUFFER_BINDING_ARRAY = 1 << 7;
        const STORAGE_RESOURCE_BINDING_ARRAY = 1 << 8;
        const PARTIALLY_BOUND_BINDING_ARRAY = 1 << 9;
        const SAMPLED_TEXTURE_STORAGE_BUFFER_NON_UNIFORM_INDEX = 1 << 10;
        const UNIFORM_BUFFER_STORAGE_TEXTURE_NON_UNIFORM_INDEX = 1 << 11;
        const DEPTH_CLIP_CONTROL = 1 << 12;
        const IMMEDIATE_DATA = 1 << 13;
        const TEXTURE_COMPRESSION_BC = 1 << 14;
        const TEXTURE_COMPRESSION_ETC2 = 1 << 15;
        const TEXTURE_COMPRESSION_ASTC = 1 << 16;
        const SHADER_F16 = 1 << 17;
        const FLOAT32_FILTERABLE = 1 << 18;
        const TEXTURE_FORMAT_16BIT_NORM = 1 << 19;
        const CUBE_ARRAY_TEXTURES = 1 << 20;
        const COMPARISON_SAMPLERS = 1 << 21;
        const TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES = 1 << 22;
        const ADDRESS_MODE_CLAMP_TO_ZERO = 1 << 23;
        const ADDRESS_MODE_CLAMP_TO_BORDER = 1 << 24;
        const DUAL_SOURCE_BLENDING = 1 << 25;
    }
}

pub const GRAPHICS_FEATURE_NAMES: [(GraphicsFeatures, &str); 26] = [
    (GraphicsFeatures::TIMESTAMP_QUERY, "TIMESTAMP_QUERY"),
    (
        GraphicsFeatures::TIMESTAMP_QUERY_INSIDE_ENCODERS,
        "TIMESTAMP_QUERY_INSIDE_ENCODERS",
    ),
    (GraphicsFeatures::MULTIVIEW, "MULTIVIEW"),
    (GraphicsFeatures::INDIRECT_FIRST_INSTANCE, "INDIRECT_FIRST_INSTANCE"),
    (GraphicsFeatures::MULTI_DRAW_INDIRECT, "MULTI_DRAW_INDIRECT"),
    (GraphicsFeatures::MULTI_DRAW_INDIRECT_COUNT, "MULTI_DRAW_INDIRECT_COUNT"),
    (GraphicsFeatures::TEXTURE_BINDING_ARRAY, "TEXTURE_BINDING_ARRAY"),
    (GraphicsFeatures::BUFFER_BINDING_ARRAY, "BUFFER_BINDING_ARRAY"),
    (
        GraphicsFeatures::STORAGE_RESOURCE_BINDING_ARRAY,
        "STORAGE_RESOURCE_BINDING_ARRAY",
    ),
    (
        GraphicsFeatures::PARTIALLY_BOUND_BINDING_ARRAY,
        "PARTIALLY_BOUND_BINDING_ARRAY",
    ),
    (
        GraphicsFeatures::SAMPLED_TEXTURE_STORAGE_BUFFER_NON_UNIFORM_INDEX,
        "SAMPLED_TEXTURE_STORAGE_BUFFER_NON_UNIFORM_INDEX",
    ),
    (
        GraphicsFeatures::UNIFORM_BUFFER_STORAGE_TEXTURE_NON_UNIFORM_INDEX,
        "UNIFORM_BUFFER_STORAGE_TEXTURE_NON_UNIFORM_INDEX",
    ),
    (GraphicsFeatures::DEPTH_CLIP_CONTROL, "DEPTH_CLIP_CONTROL"),
    (GraphicsFeatures::IMMEDIATE_DATA, "IMMEDIATE_DATA"),
    (GraphicsFeatures::TEXTURE_COMPRESSION_BC, "TEXTURE_COMPRESSION_BC"),
    (GraphicsFeatures::TEXTURE_COMPRESSION_ETC2, "TEXTURE_COMPRESSION_ETC2"),
    (GraphicsFeatures::TEXTURE_COMPRESSION_ASTC, "TEXTURE_COMPRESSION_ASTC"),
    (GraphicsFeatures::SHADER_F16, "SHADER_F16"),
    (GraphicsFeatures::FLOAT32_FILTERABLE, "FLOAT32_FILTERABLE"),
    (GraphicsFeatures::TEXTURE_FORMAT_16BIT_NORM, "TEXTURE_FORMAT_16BIT_NORM"),
    (GraphicsFeatures::CUBE_ARRAY_TEXTURES, "CUBE_ARRAY_TEXTURES"),
    (GraphicsFeatures::COMPARISON_SAMPLERS, "COMPARISON_SAMPLERS"),
    (
        GraphicsFeatures::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES,
        "TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES",
    ),
    (
        GraphicsFeatures::ADDRESS_MODE_CLAMP_TO_ZERO,
        "ADDRESS_MODE_CLAMP_TO_ZERO",
    ),
    (
        GraphicsFeatures::ADDRESS_MODE_CLAMP_TO_BORDER,
        "ADDRESS_MODE_CLAMP_TO_BORDER",
    ),
    (GraphicsFeatures::DUAL_SOURCE_BLENDING, "DUAL_SOURCE_BLENDING"),
];

#[must_use]
pub fn first_graphics_feature_name(features: GraphicsFeatures) -> Option<&'static str> {
    GRAPHICS_FEATURE_NAMES
        .into_iter()
        .find_map(|(feature, name)| features.contains(feature).then_some(name))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphicsLimits {
    pub max_texture_dimension_1d: u32,
    pub max_texture_dimension_2d: u32,
    pub max_texture_dimension_3d: u32,
    pub max_texture_array_layers: u32,
    pub max_bind_groups: u32,
    pub max_bindings_per_bind_group: u32,
    pub max_binding_array_sampled_image_elements_per_shader_stage: u32,
    pub max_binding_array_storage_image_elements_per_shader_stage: u32,
    pub max_binding_array_uniform_buffer_elements_per_shader_stage: u32,
    pub max_binding_array_storage_buffer_elements_per_shader_stage: u32,
    pub max_binding_array_sampler_elements_per_shader_stage: u32,
    pub max_sampled_textures_per_shader_stage: u32,
    pub max_samplers_per_shader_stage: u32,
    pub max_storage_buffers_per_shader_stage: u32,
    pub max_storage_textures_per_shader_stage: u32,
    pub max_uniform_buffers_per_shader_stage: u32,
    pub max_dynamic_uniform_buffers_per_pipeline_layout: u32,
    pub max_dynamic_storage_buffers_per_pipeline_layout: u32,
    pub max_uniform_buffer_binding_size: u64,
    pub max_storage_buffer_binding_size: u64,
    pub min_uniform_buffer_offset_alignment: u32,
    pub min_storage_buffer_offset_alignment: u32,
    pub max_buffer_size: u64,
    pub max_vertex_buffers: u32,
    pub max_vertex_attributes: u32,
    pub max_vertex_buffer_array_stride: u32,
    pub max_inter_stage_shader_components: u32,
    pub max_inter_stage_shader_variables: u32,
    pub max_color_attachments: u32,
    pub max_color_attachment_bytes_per_sample: u32,
    pub max_compute_workgroup_storage_size: u32,
    pub max_compute_workgroup_size: [u32; 3],
    pub max_compute_invocations_per_workgroup: u32,
    pub max_compute_workgroups_per_dimension: u32,
    pub max_immediate_data_size: u32,
    pub max_non_sampler_bindings: u32,
    pub max_multiview_view_count: u32,
}

impl Default for GraphicsLimits {
    fn default() -> Self {
        Self {
            max_texture_dimension_1d: 8_192,
            max_texture_dimension_2d: 8_192,
            max_texture_dimension_3d: 2_048,
            max_texture_array_layers: 256,
            max_bind_groups: 4,
            max_bindings_per_bind_group: 1_000,
            max_binding_array_sampled_image_elements_per_shader_stage: 0,
            max_binding_array_storage_image_elements_per_shader_stage: 0,
            max_binding_array_uniform_buffer_elements_per_shader_stage: 0,
            max_binding_array_storage_buffer_elements_per_shader_stage: 0,
            max_binding_array_sampler_elements_per_shader_stage: 0,
            max_sampled_textures_per_shader_stage: 16,
            max_samplers_per_shader_stage: 16,
            max_storage_buffers_per_shader_stage: 8,
            max_storage_textures_per_shader_stage: 4,
            max_uniform_buffers_per_shader_stage: 12,
            max_dynamic_uniform_buffers_per_pipeline_layout: 8,
            max_dynamic_storage_buffers_per_pipeline_layout: 4,
            max_uniform_buffer_binding_size: 64 << 10,
            max_storage_buffer_binding_size: 128 << 20,
            min_uniform_buffer_offset_alignment: 256,
            min_storage_buffer_offset_alignment: 256,
            max_buffer_size: 256 << 20,
            max_vertex_buffers: 8,
            max_vertex_attributes: 16,
            max_vertex_buffer_array_stride: 2_048,
            max_inter_stage_shader_components: 60,
            max_inter_stage_shader_variables: 16,
            max_color_attachments: 8,
            max_color_attachment_bytes_per_sample: 32,
            max_compute_workgroup_storage_size: 16_384,
            max_compute_workgroup_size: [256, 256, 64],
            max_compute_invocations_per_workgroup: 256,
            max_compute_workgroups_per_dimension: 65_535,
            max_immediate_data_size: 0,
            max_non_sampler_bindings: 1_000_000,
            max_multiview_view_count: 1,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphicsCapabilities {
    pub features: GraphicsFeatures,
    pub limits: GraphicsLimits,
    pub formats: Vec<TextureFormatCapabilities>,
    pub timestamp_period_picoseconds: Fact<u64>,
}

impl GraphicsCapabilities {
    /// What every WebGPU device has: WebGPU's default limits, and the
    /// features the wgpu backend reports on any adapter, which every other
    /// backend reports too. No per-format capabilities and no timestamp
    /// period are known.
    #[must_use]
    pub fn webgpu() -> Self {
        Self {
            features: GraphicsFeatures::CUBE_ARRAY_TEXTURES
                | GraphicsFeatures::COMPARISON_SAMPLERS
                | GraphicsFeatures::MULTI_DRAW_INDIRECT,
            limits: GraphicsLimits::default(),
            formats: Vec::new(),
            timestamp_period_picoseconds: Fact::unavailable(),
        }
    }
}

/// Names one physical device the same way in every process, unlike the
/// backend adapter index: the Vulkan device UUID, the Metal registry ID or the
/// PCI bus address.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PhysicalDeviceId {
    Uuid([u8; 16]),
    Registry(u64),
    Pci(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdapterInfo {
    pub backend: BackendId,
    pub backend_adapter_index: u32,
    pub name: String,
    pub vendor_id: Option<u32>,
    pub device_id: Option<u32>,
    pub driver: Option<String>,
    pub physical_device_id: Option<PhysicalDeviceId>,
    pub device_class: DeviceClass,
    pub address_space: Fact<AddressSpace>,
    pub power_class: Fact<PowerClass>,
    pub removable: Fact<bool>,
    pub headless: Fact<bool>,
    pub queues: Vec<QueueInfo>,
    pub memory_heaps: Vec<MemoryHeapInfo>,
    pub capabilities: GraphicsCapabilities,
}

/// Whether `policy` admits an adapter of `class`.
#[must_use]
pub const fn software_adapter_admits(policy: SoftwareAdapterPolicy, class: DeviceClass) -> bool {
    match policy {
        SoftwareAdapterPolicy::Forbid => !matches!(class, DeviceClass::Software),
        SoftwareAdapterPolicy::Require => matches!(class, DeviceClass::Software),
        SoftwareAdapterPolicy::Allow => true,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdapterSelection {
    pub preference: DevicePreference,
    pub software: SoftwareAdapterPolicy,
}

impl Default for AdapterSelection {
    fn default() -> Self {
        Self {
            preference: DevicePreference::Auto,
            software: SoftwareAdapterPolicy::Forbid,
        }
    }
}

#[cfg(test)]
#[path = "tests/adapter/mod.rs"]
mod tests;
