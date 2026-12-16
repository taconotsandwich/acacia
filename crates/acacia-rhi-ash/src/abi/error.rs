use std::{error::Error, fmt, num::TryFromIntError, string::FromUtf8Error};

use acacia_rhi::{GraphicsFeatures, ShaderAbiValidationError, ShaderEntryPointId, ShaderStage};

use crate::ShaderBindingKey;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AshAbiError {
    ReflectionEncode(postcard::Error),
    ReflectionDecode(postcard::Error),
    InvalidMagic {
        actual: [u8; 4],
        expected: [u8; 4],
    },
    UnsupportedVersion {
        actual: u32,
        expected: u32,
    },
    TrailingReflectionBytes {
        remaining: usize,
    },
    TrailingBytes {
        remaining: usize,
    },
    ZeroEntryPointId {
        namespace: u64,
        local: u64,
    },
    UnknownEntryFlags {
        flags: u8,
    },
    NonCanonicalBakedConstant {
        id: u32,
        tag: u8,
        bits: u32,
    },
    UnknownBakedConstantType {
        id: u32,
        tag: u8,
    },
    ZeroTargetApiVersion {
        api_version: [u16; 3],
    },
    ZeroTargetSpirvVersion {
        spirv_version: [u16; 2],
    },
    InvalidShaderAbi(ShaderAbiValidationError),
    ComputeWorkgroupSizeMissingOrZero {
        entry: ShaderEntryPointId,
        workgroup_size: Option<[u32; 3]>,
    },
    RenderEntryHasWorkgroupMetadata {
        entry: ShaderEntryPointId,
        stage: ShaderStage,
        workgroup_size: Option<[u32; 3]>,
        workgroup_memory_size: u32,
    },
    InvalidPushConstantSize {
        entry: ShaderEntryPointId,
        size: u32,
        alignment: u32,
    },
    BindingMapsNotCanonicalOrder {
        entry: ShaderEntryPointId,
        previous: (u32, u32),
        current: (u32, u32),
    },
    DuplicateDescriptorBinding {
        entry: ShaderEntryPointId,
        descriptor_set: u32,
        descriptor_binding: u32,
    },
    SizedBindingsNotCanonicalOrder {
        entry: ShaderEntryPointId,
        previous: (u32, u32),
        current: (u32, u32),
    },
    BufferBindingRequirementsNotCanonicalOrder {
        entry: ShaderEntryPointId,
        previous: (u32, u32),
        current: (u32, u32),
    },
    ZeroBufferBindingRequirementSize {
        entry: ShaderEntryPointId,
        group: u32,
        binding: u32,
    },
    BakedConstantsNotCanonicalOrder {
        entry: ShaderEntryPointId,
        previous: u32,
        current: u32,
    },
    NonFiniteBakedConstant {
        entry: ShaderEntryPointId,
        id: u32,
    },
    UnmappedBufferBindingRequirement {
        entry: ShaderEntryPointId,
        group: u32,
        binding: u32,
    },
    SizedBindingMissingBufferRequirement {
        entry: ShaderEntryPointId,
        group: u32,
        binding: u32,
    },
    UnknownShaderStage {
        value: u8,
    },
    FieldExceedsU32 {
        field: &'static str,
        source: TryFromIntError,
    },
    FieldExceedsU16 {
        field: &'static str,
        source: TryFromIntError,
    },
    FieldExceedsUsize {
        field: &'static str,
        source: TryFromIntError,
    },
    TruncatedField {
        field: &'static str,
        needed: usize,
        remaining: usize,
    },
    NonZeroReservedField {
        field: &'static str,
    },
    InvalidUtf8 {
        field: &'static str,
        source: FromUtf8Error,
    },
    CollectionCountExceedsRemainingBytes {
        count: usize,
        minimum_entry_bytes: usize,
        remaining: usize,
    },
    ZeroReflectionPayloadDigest,
    ReflectionEntryCountMismatch {
        reflection_entries: usize,
        shader_entries: usize,
    },
    UnknownRequiredGraphicsFeatures {
        features: GraphicsFeatures,
    },
    ReflectionBindingsMismatch {
        entry: ShaderEntryPointId,
    },
    EmptyReflectionBindingArray {
        entry: ShaderEntryPointId,
        key: ShaderBindingKey,
    },
    ReflectionBufferRequirementMismatch {
        entry: ShaderEntryPointId,
        key: ShaderBindingKey,
        reflected_minimum_size: Option<u64>,
        abi_minimum_size: Option<u64>,
    },
    SamplingPairsNotCanonicalOrder {
        entry: ShaderEntryPointId,
    },
    InvalidSamplingPairBindings {
        entry: ShaderEntryPointId,
        texture: ShaderBindingKey,
        sampler: ShaderBindingKey,
    },
    StageLocationsNotCanonicalOrder {
        entry: ShaderEntryPointId,
        kind: &'static str,
        previous: (u32, Option<u32>),
        current: (u32, Option<u32>),
    },
    InvalidStageLocation {
        entry: ShaderEntryPointId,
        kind: &'static str,
        location: u32,
        components: u8,
        scalar_width: u8,
        blend_src: Option<u32>,
    },
}

impl fmt::Display for AshAbiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ReflectionEncode(error) => write!(f, "Vulkan reflection encoding failed: {error}"),
            Self::ReflectionDecode(error) => write!(f, "invalid Vulkan reflection: {error}"),
            Self::InvalidMagic { actual, expected } => {
                write!(f, "Vulkan ABI magic {actual:?} does not match expected {expected:?}")
            }
            Self::UnsupportedVersion { actual, expected } => {
                write!(
                    f,
                    "Vulkan shader ABI: unsupported version {actual}; expected {expected}"
                )
            }
            Self::TrailingReflectionBytes { remaining } => {
                write!(f, "{remaining} trailing bytes inside Vulkan reflection")
            }
            Self::TrailingBytes { remaining } => write!(f, "{remaining} trailing bytes after Vulkan ABI"),
            Self::ZeroEntryPointId { namespace, local } => {
                write!(f, "Vulkan ABI entry point ID ({namespace}, {local}) is zero")
            }
            Self::UnknownEntryFlags { flags } => write!(f, "unknown Vulkan ABI entry flags {flags:#x}"),
            Self::NonCanonicalBakedConstant { id, tag, bits } => {
                write!(
                    f,
                    "Vulkan ABI baked constant {id} (tag {tag}) has noncanonical bits {bits:#x}"
                )
            }
            Self::UnknownBakedConstantType { id, tag } => {
                write!(f, "unknown Vulkan baked constant type {tag} for constant {id}")
            }
            Self::ZeroTargetApiVersion { api_version } => {
                write!(f, "Vulkan ABI target names zero API version {api_version:?}")
            }
            Self::ZeroTargetSpirvVersion { spirv_version } => {
                write!(f, "Vulkan ABI target names zero SPIR-V version {spirv_version:?}")
            }
            Self::InvalidShaderAbi(error) => write!(f, "{error}"),
            Self::ComputeWorkgroupSizeMissingOrZero { entry, workgroup_size } => write!(
                f,
                "Vulkan compute entry {entry:?} has invalid workgroup size {workgroup_size:?}"
            ),
            Self::RenderEntryHasWorkgroupMetadata {
                entry,
                stage,
                workgroup_size,
                workgroup_memory_size,
            } => write!(
                f,
                "Vulkan {stage:?} entry {entry:?} contains compute workgroup metadata \
                 (size {workgroup_size:?}, memory {workgroup_memory_size}B)"
            ),
            Self::InvalidPushConstantSize { entry, size, alignment } => write!(
                f,
                "Vulkan entry {entry:?} push-constant size {size} is zero or not aligned to {alignment}"
            ),
            Self::BindingMapsNotCanonicalOrder {
                entry,
                previous,
                current,
            } => write!(
                f,
                "Vulkan entry {entry:?} binding maps are not in canonical order \
                 ({previous:?} precedes {current:?})"
            ),
            Self::DuplicateDescriptorBinding {
                entry,
                descriptor_set,
                descriptor_binding,
            } => write!(
                f,
                "Vulkan entry {entry:?} binding maps collide on descriptor {descriptor_set}:{descriptor_binding}"
            ),
            Self::SizedBindingsNotCanonicalOrder {
                entry,
                previous,
                current,
            } => write!(
                f,
                "Vulkan entry {entry:?} sized bindings are not in canonical order \
                 ({previous:?} precedes {current:?})"
            ),
            Self::BufferBindingRequirementsNotCanonicalOrder {
                entry,
                previous,
                current,
            } => write!(
                f,
                "Vulkan entry {entry:?} buffer binding requirements are not in canonical order \
                 ({previous:?} precedes {current:?})"
            ),
            Self::ZeroBufferBindingRequirementSize { entry, group, binding } => write!(
                f,
                "Vulkan entry {entry:?} buffer binding requirement {group}:{binding} has zero minimum size"
            ),
            Self::BakedConstantsNotCanonicalOrder {
                entry,
                previous,
                current,
            } => write!(
                f,
                "Vulkan entry {entry:?} baked constants are not in canonical order ({previous} precedes {current})"
            ),
            Self::NonFiniteBakedConstant { entry, id } => {
                write!(f, "Vulkan entry {entry:?} baked constant {id} is not finite")
            }
            Self::UnmappedBufferBindingRequirement { entry, group, binding } => write!(
                f,
                "Vulkan entry {entry:?} buffer binding requirement {group}:{binding} \
                 does not reference a mapped binding"
            ),
            Self::SizedBindingMissingBufferRequirement { entry, group, binding } => write!(
                f,
                "Vulkan entry {entry:?} sized binding {group}:{binding} \
                 does not reference a required buffer binding"
            ),
            Self::UnknownShaderStage { value } => write!(f, "unknown Vulkan shader stage {value}"),
            Self::FieldExceedsU32 { field, source } => write!(f, "Vulkan ABI {field} exceeds u32: {source}"),
            Self::FieldExceedsU16 { field, source } => write!(f, "Vulkan ABI {field} exceeds u16: {source}"),
            Self::FieldExceedsUsize { field, source } => write!(f, "Vulkan ABI {field} exceeds usize: {source}"),
            Self::TruncatedField {
                field,
                needed,
                remaining,
            } => write!(
                f,
                "truncated Vulkan ABI {field}: needed {needed} bytes, {remaining} remaining"
            ),
            Self::NonZeroReservedField { field } => write!(f, "nonzero Vulkan ABI {field}"),
            Self::InvalidUtf8 { field, source } => write!(f, "Vulkan ABI {field} is not UTF-8: {source}"),
            Self::CollectionCountExceedsRemainingBytes {
                count,
                minimum_entry_bytes,
                remaining,
            } => write!(
                f,
                "Vulkan ABI collection count {count} ({minimum_entry_bytes}B min/entry) \
                 exceeds {remaining} remaining bytes"
            ),
            Self::ZeroReflectionPayloadDigest => f.write_str("Vulkan reflection payload digest is all zero"),
            Self::ReflectionEntryCountMismatch {
                reflection_entries,
                shader_entries,
            } => write!(
                f,
                "Vulkan reflection has {reflection_entries} entries, expected {shader_entries}"
            ),
            Self::UnknownRequiredGraphicsFeatures { features } => {
                write!(f, "Vulkan reflection requires unknown graphics features {features:?}")
            }
            Self::ReflectionBindingsMismatch { entry } => {
                write!(
                    f,
                    "Vulkan reflection bindings for entry {entry:?} differ from the ABI map"
                )
            }
            Self::EmptyReflectionBindingArray { entry, key } => write!(
                f,
                "Vulkan reflection binding {}:{} for entry {entry:?} has an empty binding array",
                key.descriptor_set, key.binding
            ),
            Self::ReflectionBufferRequirementMismatch {
                entry,
                key,
                reflected_minimum_size,
                abi_minimum_size,
            } => write!(
                f,
                "Vulkan reflection buffer requirement at {}:{} for entry {entry:?} \
                 (reflected {reflected_minimum_size:?}, ABI {abi_minimum_size:?}) disagrees",
                key.descriptor_set, key.binding
            ),
            Self::SamplingPairsNotCanonicalOrder { entry } => {
                write!(f, "Vulkan sampling pairs for entry {entry:?} are not canonical")
            }
            Self::InvalidSamplingPairBindings {
                entry,
                texture,
                sampler,
            } => write!(
                f,
                "Vulkan sampling pair ({}:{}, {}:{}) for entry {entry:?} references invalid bindings",
                texture.descriptor_set, texture.binding, sampler.descriptor_set, sampler.binding
            ),
            Self::StageLocationsNotCanonicalOrder {
                entry,
                kind,
                previous,
                current,
            } => write!(
                f,
                "Vulkan reflected {kind} locations for entry {entry:?} are not in canonical order \
                 ({previous:?} precedes {current:?})"
            ),
            Self::InvalidStageLocation {
                entry,
                kind,
                location,
                components,
                scalar_width,
                blend_src,
            } => write!(
                f,
                "Vulkan reflected {kind} location {location} for entry {entry:?} is invalid \
                 (components {components}, width {scalar_width}, blend_src {blend_src:?})"
            ),
        }
    }
}

impl Error for AshAbiError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::ReflectionEncode(error) | Self::ReflectionDecode(error) => Some(error),
            Self::InvalidShaderAbi(error) => Some(error),
            Self::FieldExceedsU32 { source, .. }
            | Self::FieldExceedsU16 { source, .. }
            | Self::FieldExceedsUsize { source, .. } => Some(source),
            Self::InvalidUtf8 { source, .. } => Some(source),
            _ => None,
        }
    }
}
