use std::{num::TryFromIntError, string::FromUtf8Error};

use acacia_rhi::{GraphicsFeatures, ShaderAbiValidationError, ShaderEntryPointId, ShaderStage};

use crate::ShaderBindingKey;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AshAbiError {
    #[error("Vulkan reflection encoding failed: {0}")]
    ReflectionEncode(#[source] postcard::Error),
    #[error("invalid Vulkan reflection: {0}")]
    ReflectionDecode(#[source] postcard::Error),
    #[error("Vulkan ABI magic {actual:?} does not match expected {expected:?}")]
    InvalidMagic { actual: [u8; 4], expected: [u8; 4] },
    #[error("Vulkan shader ABI: unsupported version {actual}; expected {expected}")]
    UnsupportedVersion { actual: u32, expected: u32 },
    #[error("{remaining} trailing bytes inside Vulkan reflection")]
    TrailingReflectionBytes { remaining: usize },
    #[error("{remaining} trailing bytes after Vulkan ABI")]
    TrailingBytes { remaining: usize },
    #[error("Vulkan ABI entry point ID ({namespace}, {local}) is zero")]
    ZeroEntryPointId { namespace: u64, local: u64 },
    #[error("unknown Vulkan ABI entry flags {flags:#x}")]
    UnknownEntryFlags { flags: u8 },
    #[error("Vulkan ABI baked constant {id} (tag {tag}) has noncanonical bits {bits:#x}")]
    NonCanonicalBakedConstant { id: u32, tag: u8, bits: u32 },
    #[error("unknown Vulkan baked constant type {tag} for constant {id}")]
    UnknownBakedConstantType { id: u32, tag: u8 },
    #[error("Vulkan ABI target names zero API version {api_version:?}")]
    ZeroTargetApiVersion { api_version: [u16; 3] },
    #[error("Vulkan ABI target names zero SPIR-V version {spirv_version:?}")]
    ZeroTargetSpirvVersion { spirv_version: [u16; 2] },
    #[error("{0}")]
    InvalidShaderAbi(#[source] ShaderAbiValidationError),
    #[error("Vulkan compute entry {entry:?} has invalid workgroup size {workgroup_size:?}")]
    ComputeWorkgroupSizeMissingOrZero {
        entry: ShaderEntryPointId,
        workgroup_size: Option<[u32; 3]>,
    },
    #[error(
        "Vulkan {stage:?} entry {entry:?} contains compute workgroup metadata \
         (size {workgroup_size:?}, memory {workgroup_memory_size}B)"
    )]
    RenderEntryHasWorkgroupMetadata {
        entry: ShaderEntryPointId,
        stage: ShaderStage,
        workgroup_size: Option<[u32; 3]>,
        workgroup_memory_size: u32,
    },
    #[error("Vulkan entry {entry:?} push-constant size {size} is zero or not aligned to {alignment}")]
    InvalidPushConstantSize {
        entry: ShaderEntryPointId,
        size: u32,
        alignment: u32,
    },
    #[error("Vulkan entry {entry:?} binding maps are not in canonical order ({previous:?} precedes {current:?})")]
    BindingMapsNotCanonicalOrder {
        entry: ShaderEntryPointId,
        previous: (u32, u32),
        current: (u32, u32),
    },
    #[error("Vulkan entry {entry:?} binding maps collide on descriptor {descriptor_set}:{descriptor_binding}")]
    DuplicateDescriptorBinding {
        entry: ShaderEntryPointId,
        descriptor_set: u32,
        descriptor_binding: u32,
    },
    #[error("Vulkan entry {entry:?} sized bindings are not in canonical order ({previous:?} precedes {current:?})")]
    SizedBindingsNotCanonicalOrder {
        entry: ShaderEntryPointId,
        previous: (u32, u32),
        current: (u32, u32),
    },
    #[error(
        "Vulkan entry {entry:?} buffer binding requirements are not in canonical order \
         ({previous:?} precedes {current:?})"
    )]
    BufferBindingRequirementsNotCanonicalOrder {
        entry: ShaderEntryPointId,
        previous: (u32, u32),
        current: (u32, u32),
    },
    #[error("Vulkan entry {entry:?} buffer binding requirement {group}:{binding} has zero minimum size")]
    ZeroBufferBindingRequirementSize {
        entry: ShaderEntryPointId,
        group: u32,
        binding: u32,
    },
    #[error("Vulkan entry {entry:?} baked constants are not in canonical order ({previous} precedes {current})")]
    BakedConstantsNotCanonicalOrder {
        entry: ShaderEntryPointId,
        previous: u32,
        current: u32,
    },
    #[error("Vulkan entry {entry:?} baked constant {id} is not finite")]
    NonFiniteBakedConstant { entry: ShaderEntryPointId, id: u32 },
    #[error("Vulkan entry {entry:?} buffer binding requirement {group}:{binding} does not reference a mapped binding")]
    UnmappedBufferBindingRequirement {
        entry: ShaderEntryPointId,
        group: u32,
        binding: u32,
    },
    #[error("Vulkan entry {entry:?} sized binding {group}:{binding} does not reference a required buffer binding")]
    SizedBindingMissingBufferRequirement {
        entry: ShaderEntryPointId,
        group: u32,
        binding: u32,
    },
    #[error("unknown Vulkan shader stage {value}")]
    UnknownShaderStage { value: u8 },
    #[error("Vulkan ABI {field} exceeds u32: {source}")]
    FieldExceedsU32 {
        field: &'static str,
        #[source]
        source: TryFromIntError,
    },
    #[error("Vulkan ABI {field} exceeds u16: {source}")]
    FieldExceedsU16 {
        field: &'static str,
        #[source]
        source: TryFromIntError,
    },
    #[error("Vulkan ABI {field} exceeds usize: {source}")]
    FieldExceedsUsize {
        field: &'static str,
        #[source]
        source: TryFromIntError,
    },
    #[error("truncated Vulkan ABI {field}: needed {needed} bytes, {remaining} remaining")]
    TruncatedField {
        field: &'static str,
        needed: usize,
        remaining: usize,
    },
    #[error("nonzero Vulkan ABI {field}")]
    NonZeroReservedField { field: &'static str },
    #[error("Vulkan ABI {field} is not UTF-8: {source}")]
    InvalidUtf8 {
        field: &'static str,
        #[source]
        source: FromUtf8Error,
    },
    #[error(
        "Vulkan ABI collection count {count} ({minimum_entry_bytes}B min/entry) exceeds {remaining} remaining bytes"
    )]
    CollectionCountExceedsRemainingBytes {
        count: usize,
        minimum_entry_bytes: usize,
        remaining: usize,
    },
    #[error("Vulkan reflection payload digest is all zero")]
    ZeroReflectionPayloadDigest,
    #[error("Vulkan reflection has {reflection_entries} entries, expected {shader_entries}")]
    ReflectionEntryCountMismatch {
        reflection_entries: usize,
        shader_entries: usize,
    },
    #[error("Vulkan reflection requires unknown graphics features {features:?}")]
    UnknownRequiredGraphicsFeatures { features: GraphicsFeatures },
    #[error("Vulkan reflection bindings for entry {entry:?} differ from the ABI map")]
    ReflectionBindingsMismatch { entry: ShaderEntryPointId },
    #[error(
        "Vulkan reflection binding {}:{} for entry {entry:?} has an empty binding array",
        .key.descriptor_set, .key.binding
    )]
    EmptyReflectionBindingArray {
        entry: ShaderEntryPointId,
        key: ShaderBindingKey,
    },
    #[error(
        "Vulkan reflection buffer requirement at {}:{} for entry {entry:?} \
         (reflected {reflected_minimum_size:?}, ABI {abi_minimum_size:?}) disagrees",
        .key.descriptor_set, .key.binding
    )]
    ReflectionBufferRequirementMismatch {
        entry: ShaderEntryPointId,
        key: ShaderBindingKey,
        reflected_minimum_size: Option<u64>,
        abi_minimum_size: Option<u64>,
    },
    #[error("Vulkan sampling pairs for entry {entry:?} are not canonical")]
    SamplingPairsNotCanonicalOrder { entry: ShaderEntryPointId },
    #[error(
        "Vulkan sampling pair ({}:{}, {}:{}) for entry {entry:?} references invalid bindings",
        .texture.descriptor_set, .texture.binding, .sampler.descriptor_set, .sampler.binding
    )]
    InvalidSamplingPairBindings {
        entry: ShaderEntryPointId,
        texture: ShaderBindingKey,
        sampler: ShaderBindingKey,
    },
    #[error(
        "Vulkan reflected {kind} locations for entry {entry:?} are not in canonical order \
         ({previous:?} precedes {current:?})"
    )]
    StageLocationsNotCanonicalOrder {
        entry: ShaderEntryPointId,
        kind: &'static str,
        previous: (u32, Option<u32>),
        current: (u32, Option<u32>),
    },
    #[error(
        "Vulkan reflected {kind} location {location} for entry {entry:?} is invalid \
         (components {components}, width {scalar_width}, blend_src {blend_src:?})"
    )]
    InvalidStageLocation {
        entry: ShaderEntryPointId,
        kind: &'static str,
        location: u32,
        components: u8,
        scalar_width: u8,
        blend_src: Option<u32>,
    },
}
