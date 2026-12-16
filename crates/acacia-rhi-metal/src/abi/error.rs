use std::{error::Error, fmt, num::TryFromIntError, string::FromUtf8Error};

use acacia_rhi::{ShaderAbiValidationError, ShaderEntryPointId, ShaderStage};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MetalAbiError {
    InvalidMagic {
        actual: [u8; 4],
        expected: [u8; 4],
    },
    UnsupportedVersion {
        actual: u32,
        expected: u32,
    },
    UnknownTargetPlatform {
        value: u8,
    },
    UnknownTargetEnvironment {
        value: u8,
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
    InvalidShaderAbi(ShaderAbiValidationError),
    EmptyName {
        field: &'static str,
    },
    NameContainsNul {
        field: &'static str,
    },
    DuplicateLogicalEntryPoint {
        stage: ShaderStage,
        name: String,
    },
    ComputeWorkgroupSizeMissingOrZero {
        entry: ShaderEntryPointId,
        workgroup_size: Option<[u32; 3]>,
    },
    RenderEntryHasWorkgroupMetadata {
        entry: ShaderEntryPointId,
        stage: ShaderStage,
        workgroup_size: Option<[u32; 3]>,
        workgroup_memory_size: u32,
        threadgroup_memory_count: usize,
    },
    ZeroThreadgroupMemoryLength {
        entry: ShaderEntryPointId,
        index: usize,
    },
    ThreadgroupMemoryCountExceedsLimit {
        entry: ShaderEntryPointId,
        count: usize,
        max: usize,
    },
    ThreadgroupMemoryExceedsWorkgroupMemory {
        entry: ShaderEntryPointId,
        workgroup_memory_size: u32,
    },
    InvalidImmediateDataSize {
        entry: ShaderEntryPointId,
        size: u32,
        alignment: u32,
    },
    ImmediateDataSlotMismatch {
        entry: ShaderEntryPointId,
        size: Option<u32>,
        slot: Option<u16>,
    },
    SizedBindingsSlotMismatch {
        entry: ShaderEntryPointId,
        sized_binding_count: usize,
        slot: Option<u16>,
    },
    BindingMapsNotCanonicalOrder {
        entry: ShaderEntryPointId,
        previous: (u32, u32),
        current: (u32, u32),
    },
    DuplicateSizedBinding {
        entry: ShaderEntryPointId,
        group: u32,
        binding: u32,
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
    FunctionConstantsNotCanonicalOrder {
        entry: ShaderEntryPointId,
        previous: u32,
        current: u32,
    },
    BakedConstantsNotCanonicalOrder {
        entry: ShaderEntryPointId,
        previous: u32,
        current: u32,
    },
    BakedConstantOverlapsFunctionConstant {
        entry: ShaderEntryPointId,
        id: u32,
    },
    NonFiniteBakedConstant {
        entry: ShaderEntryPointId,
        id: u32,
    },
    ReservedSlotSentinelUsed {
        entry: ShaderEntryPointId,
        field: &'static str,
    },
    InvalidBindingSlotClassCount {
        entry: ShaderEntryPointId,
        group: u32,
        binding: u32,
        class_count: usize,
    },
    DuplicateNativeSlot {
        entry: ShaderEntryPointId,
        kind: &'static str,
        slot: u16,
    },
    SizedBindingReferencesNonBuffer {
        entry: ShaderEntryPointId,
        group: u32,
        binding: u32,
    },
    UnmappedBufferBindingRequirement {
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
}

impl fmt::Display for MetalAbiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidMagic { actual, expected } => {
                write!(f, "Metal ABI magic {actual:?} does not match expected {expected:?}")
            }
            Self::UnsupportedVersion { actual, expected } => {
                write!(f, "Metal shader ABI: unsupported version {actual}; expected {expected}")
            }
            Self::UnknownTargetPlatform { value } => write!(f, "unknown Metal target platform {value}"),
            Self::UnknownTargetEnvironment { value } => write!(f, "unknown Metal target environment {value}"),
            Self::TrailingBytes { remaining } => write!(f, "{remaining} trailing bytes after Metal ABI"),
            Self::ZeroEntryPointId { namespace, local } => {
                write!(f, "Metal ABI entry point ID ({namespace}, {local}) is zero")
            }
            Self::UnknownEntryFlags { flags } => write!(f, "unknown Metal ABI entry flags {flags:#x}"),
            Self::NonCanonicalBakedConstant { id, tag, bits } => {
                write!(
                    f,
                    "Metal ABI baked constant {id} (tag {tag}) has noncanonical bits {bits:#x}"
                )
            }
            Self::UnknownBakedConstantType { id, tag } => {
                write!(f, "unknown Metal baked constant type {tag} for constant {id}")
            }
            Self::InvalidShaderAbi(error) => write!(f, "{error}"),
            Self::EmptyName { field } => write!(f, "Metal ABI {field} is empty"),
            Self::NameContainsNul { field } => write!(f, "Metal ABI {field} contains a NUL byte"),
            Self::DuplicateLogicalEntryPoint { stage, name } => {
                write!(f, "Metal ABI contains duplicate logical {stage:?} entry point '{name}'")
            }
            Self::ComputeWorkgroupSizeMissingOrZero { entry, workgroup_size } => write!(
                f,
                "Metal compute entry {entry:?} has invalid workgroup size {workgroup_size:?}"
            ),
            Self::RenderEntryHasWorkgroupMetadata {
                entry,
                stage,
                workgroup_size,
                workgroup_memory_size,
                threadgroup_memory_count,
            } => write!(
                f,
                "Metal {stage:?} entry {entry:?} contains compute workgroup metadata \
                 (size {workgroup_size:?}, memory {workgroup_memory_size}B, \
                 {threadgroup_memory_count} threadgroup buffers)"
            ),
            Self::ZeroThreadgroupMemoryLength { entry, index } => write!(
                f,
                "Metal entry {entry:?} threadgroup memory length at index {index} is zero"
            ),
            Self::ThreadgroupMemoryCountExceedsLimit { entry, count, max } => write!(
                f,
                "Metal entry {entry:?} has {count} threadgroup memory entries, exceeding limit {max}"
            ),
            Self::ThreadgroupMemoryExceedsWorkgroupMemory {
                entry,
                workgroup_memory_size,
            } => write!(
                f,
                "Metal entry {entry:?} dynamic threadgroup memory exceeds workgroup memory budget \
                 ({workgroup_memory_size}B)"
            ),
            Self::InvalidImmediateDataSize { entry, size, alignment } => write!(
                f,
                "Metal entry {entry:?} immediate-data size {size} is zero or not aligned to {alignment}"
            ),
            Self::ImmediateDataSlotMismatch { entry, size, slot } => write!(
                f,
                "Metal entry {entry:?} immediate-data size {size:?} conflicts with buffer slot {slot:?}"
            ),
            Self::SizedBindingsSlotMismatch {
                entry,
                sized_binding_count,
                slot,
            } => write!(
                f,
                "Metal entry {entry:?} sized binding count {sized_binding_count} \
                 conflicts with sizes buffer slot {slot:?}"
            ),
            Self::BindingMapsNotCanonicalOrder {
                entry,
                previous,
                current,
            } => write!(
                f,
                "Metal entry {entry:?} binding maps are not in canonical order \
                 ({previous:?} precedes {current:?})"
            ),
            Self::DuplicateSizedBinding { entry, group, binding } => {
                write!(f, "Metal entry {entry:?} sized bindings duplicate {group}:{binding}")
            }
            Self::BufferBindingRequirementsNotCanonicalOrder {
                entry,
                previous,
                current,
            } => write!(
                f,
                "Metal entry {entry:?} buffer binding requirements are not in canonical order \
                 ({previous:?} precedes {current:?})"
            ),
            Self::ZeroBufferBindingRequirementSize { entry, group, binding } => write!(
                f,
                "Metal entry {entry:?} buffer binding requirement {group}:{binding} has zero minimum size"
            ),
            Self::FunctionConstantsNotCanonicalOrder {
                entry,
                previous,
                current,
            } => write!(
                f,
                "Metal entry {entry:?} function constants are not in canonical order ({previous} precedes {current})"
            ),
            Self::BakedConstantsNotCanonicalOrder {
                entry,
                previous,
                current,
            } => write!(
                f,
                "Metal entry {entry:?} baked constants are not in canonical order ({previous} precedes {current})"
            ),
            Self::BakedConstantOverlapsFunctionConstant { entry, id } => write!(
                f,
                "Metal entry {entry:?} baked constant {id} overlaps a live function constant"
            ),
            Self::NonFiniteBakedConstant { entry, id } => {
                write!(f, "Metal entry {entry:?} baked constant {id} is not finite")
            }
            Self::ReservedSlotSentinelUsed { entry, field } => {
                write!(f, "Metal entry {entry:?} {field} uses the reserved no-slot sentinel")
            }
            Self::InvalidBindingSlotClassCount {
                entry,
                group,
                binding,
                class_count,
            } => write!(
                f,
                "Metal entry {entry:?} binding {group}:{binding} maps to {class_count} slot classes, expected 1"
            ),
            Self::DuplicateNativeSlot { entry, kind, slot } => {
                write!(f, "Metal entry {entry:?} collides on native {kind} slot {slot}")
            }
            Self::SizedBindingReferencesNonBuffer { entry, group, binding } => write!(
                f,
                "Metal entry {entry:?} sized binding {group}:{binding} references a non-buffer binding"
            ),
            Self::UnmappedBufferBindingRequirement { entry, group, binding } => write!(
                f,
                "Metal entry {entry:?} buffer binding requirement {group}:{binding} references an unmapped buffer"
            ),
            Self::UnknownShaderStage { value } => write!(f, "unknown Metal shader stage {value}"),
            Self::FieldExceedsU32 { field, source } => write!(f, "Metal ABI {field} exceeds u32: {source}"),
            Self::FieldExceedsU16 { field, source } => write!(f, "Metal ABI {field} exceeds u16: {source}"),
            Self::FieldExceedsUsize { field, source } => write!(f, "Metal ABI {field} exceeds usize: {source}"),
            Self::TruncatedField {
                field,
                needed,
                remaining,
            } => write!(
                f,
                "truncated Metal ABI {field}: needed {needed} bytes, {remaining} remaining"
            ),
            Self::NonZeroReservedField { field } => write!(f, "nonzero Metal ABI {field}"),
            Self::InvalidUtf8 { field, source } => write!(f, "Metal ABI {field} is not UTF-8: {source}"),
            Self::CollectionCountExceedsRemainingBytes {
                count,
                minimum_entry_bytes,
                remaining,
            } => write!(
                f,
                "Metal ABI collection count {count} ({minimum_entry_bytes}B min/entry) \
                 exceeds {remaining} remaining bytes"
            ),
        }
    }
}

impl Error for MetalAbiError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::InvalidShaderAbi(error) => Some(error),
            Self::FieldExceedsU32 { source, .. }
            | Self::FieldExceedsU16 { source, .. }
            | Self::FieldExceedsUsize { source, .. } => Some(source),
            Self::InvalidUtf8 { source, .. } => Some(source),
            _ => None,
        }
    }
}
