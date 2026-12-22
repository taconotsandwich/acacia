use std::{num::TryFromIntError, string::FromUtf8Error};

use acacia_rhi::{ShaderAbiValidationError, ShaderEntryPointId, ShaderStage};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MetalAbiError {
    #[error("Metal ABI magic {actual:?} does not match expected {expected:?}")]
    InvalidMagic { actual: [u8; 4], expected: [u8; 4] },
    #[error("Metal shader ABI: unsupported version {actual}; expected {expected}")]
    UnsupportedVersion { actual: u32, expected: u32 },
    #[error("unknown Metal target platform {value}")]
    UnknownTargetPlatform { value: u8 },
    #[error("unknown Metal target environment {value}")]
    UnknownTargetEnvironment { value: u8 },
    #[error("{remaining} trailing bytes after Metal ABI")]
    TrailingBytes { remaining: usize },
    #[error("Metal ABI entry point ID ({namespace}, {local}) is zero")]
    ZeroEntryPointId { namespace: u64, local: u64 },
    #[error("unknown Metal ABI entry flags {flags:#x}")]
    UnknownEntryFlags { flags: u8 },
    #[error("Metal ABI baked constant {id} (tag {tag}) has noncanonical bits {bits:#x}")]
    NonCanonicalBakedConstant { id: u32, tag: u8, bits: u32 },
    #[error("unknown Metal baked constant type {tag} for constant {id}")]
    UnknownBakedConstantType { id: u32, tag: u8 },
    #[error("{0}")]
    InvalidShaderAbi(#[source] ShaderAbiValidationError),
    #[error("Metal ABI {field} is empty")]
    EmptyName { field: &'static str },
    #[error("Metal ABI {field} contains a NUL byte")]
    NameContainsNul { field: &'static str },
    #[error("Metal ABI contains duplicate logical {stage:?} entry point '{name}'")]
    DuplicateLogicalEntryPoint { stage: ShaderStage, name: String },
    #[error("Metal compute entry {entry:?} has invalid workgroup size {workgroup_size:?}")]
    ComputeWorkgroupSizeMissingOrZero {
        entry: ShaderEntryPointId,
        workgroup_size: Option<[u32; 3]>,
    },
    #[error(
        "Metal {stage:?} entry {entry:?} contains compute workgroup metadata \
         (size {workgroup_size:?}, memory {workgroup_memory_size}B, \
         {threadgroup_memory_count} threadgroup buffers)"
    )]
    RenderEntryHasWorkgroupMetadata {
        entry: ShaderEntryPointId,
        stage: ShaderStage,
        workgroup_size: Option<[u32; 3]>,
        workgroup_memory_size: u32,
        threadgroup_memory_count: usize,
    },
    #[error("Metal entry {entry:?} threadgroup memory length at index {index} is zero")]
    ZeroThreadgroupMemoryLength { entry: ShaderEntryPointId, index: usize },
    #[error("Metal entry {entry:?} has {count} threadgroup memory entries, exceeding limit {max}")]
    ThreadgroupMemoryCountExceedsLimit {
        entry: ShaderEntryPointId,
        count: usize,
        max: usize,
    },
    #[error(
        "Metal entry {entry:?} dynamic threadgroup memory exceeds workgroup memory budget ({workgroup_memory_size}B)"
    )]
    ThreadgroupMemoryExceedsWorkgroupMemory {
        entry: ShaderEntryPointId,
        workgroup_memory_size: u32,
    },
    #[error("Metal entry {entry:?} immediate-data size {size} is zero or not aligned to {alignment}")]
    InvalidImmediateDataSize {
        entry: ShaderEntryPointId,
        size: u32,
        alignment: u32,
    },
    #[error("Metal entry {entry:?} immediate-data size {size:?} conflicts with buffer slot {slot:?}")]
    ImmediateDataSlotMismatch {
        entry: ShaderEntryPointId,
        size: Option<u32>,
        slot: Option<u16>,
    },
    #[error(
        "Metal entry {entry:?} sized binding count {sized_binding_count} conflicts with sizes buffer slot {slot:?}"
    )]
    SizedBindingsSlotMismatch {
        entry: ShaderEntryPointId,
        sized_binding_count: usize,
        slot: Option<u16>,
    },
    #[error("Metal entry {entry:?} binding maps are not in canonical order ({previous:?} precedes {current:?})")]
    BindingMapsNotCanonicalOrder {
        entry: ShaderEntryPointId,
        previous: (u32, u32),
        current: (u32, u32),
    },
    #[error("Metal entry {entry:?} sized bindings duplicate {group}:{binding}")]
    DuplicateSizedBinding {
        entry: ShaderEntryPointId,
        group: u32,
        binding: u32,
    },
    #[error(
        "Metal entry {entry:?} buffer binding requirements are not in canonical order \
         ({previous:?} precedes {current:?})"
    )]
    BufferBindingRequirementsNotCanonicalOrder {
        entry: ShaderEntryPointId,
        previous: (u32, u32),
        current: (u32, u32),
    },
    #[error("Metal entry {entry:?} buffer binding requirement {group}:{binding} has zero minimum size")]
    ZeroBufferBindingRequirementSize {
        entry: ShaderEntryPointId,
        group: u32,
        binding: u32,
    },
    #[error("Metal entry {entry:?} function constants are not in canonical order ({previous} precedes {current})")]
    FunctionConstantsNotCanonicalOrder {
        entry: ShaderEntryPointId,
        previous: u32,
        current: u32,
    },
    #[error("Metal entry {entry:?} baked constants are not in canonical order ({previous} precedes {current})")]
    BakedConstantsNotCanonicalOrder {
        entry: ShaderEntryPointId,
        previous: u32,
        current: u32,
    },
    #[error("Metal entry {entry:?} baked constant {id} overlaps a live function constant")]
    BakedConstantOverlapsFunctionConstant { entry: ShaderEntryPointId, id: u32 },
    #[error("Metal entry {entry:?} baked constant {id} is not finite")]
    NonFiniteBakedConstant { entry: ShaderEntryPointId, id: u32 },
    #[error("Metal entry {entry:?} {field} uses the reserved no-slot sentinel")]
    ReservedSlotSentinelUsed {
        entry: ShaderEntryPointId,
        field: &'static str,
    },
    #[error("Metal entry {entry:?} binding {group}:{binding} maps to {class_count} slot classes, expected 1")]
    InvalidBindingSlotClassCount {
        entry: ShaderEntryPointId,
        group: u32,
        binding: u32,
        class_count: usize,
    },
    #[error("Metal entry {entry:?} collides on native {kind} slot {slot}")]
    DuplicateNativeSlot {
        entry: ShaderEntryPointId,
        kind: &'static str,
        slot: u16,
    },
    #[error("Metal entry {entry:?} sized binding {group}:{binding} references a non-buffer binding")]
    SizedBindingReferencesNonBuffer {
        entry: ShaderEntryPointId,
        group: u32,
        binding: u32,
    },
    #[error("Metal entry {entry:?} buffer binding requirement {group}:{binding} references an unmapped buffer")]
    UnmappedBufferBindingRequirement {
        entry: ShaderEntryPointId,
        group: u32,
        binding: u32,
    },
    #[error("unknown Metal shader stage {value}")]
    UnknownShaderStage { value: u8 },
    #[error("Metal ABI {field} exceeds u32: {source}")]
    FieldExceedsU32 {
        field: &'static str,
        #[source]
        source: TryFromIntError,
    },
    #[error("Metal ABI {field} exceeds u16: {source}")]
    FieldExceedsU16 {
        field: &'static str,
        #[source]
        source: TryFromIntError,
    },
    #[error("Metal ABI {field} exceeds usize: {source}")]
    FieldExceedsUsize {
        field: &'static str,
        #[source]
        source: TryFromIntError,
    },
    #[error("truncated Metal ABI {field}: needed {needed} bytes, {remaining} remaining")]
    TruncatedField {
        field: &'static str,
        needed: usize,
        remaining: usize,
    },
    #[error("nonzero Metal ABI {field}")]
    NonZeroReservedField { field: &'static str },
    #[error("Metal ABI {field} is not UTF-8: {source}")]
    InvalidUtf8 {
        field: &'static str,
        #[source]
        source: FromUtf8Error,
    },
    #[error(
        "Metal ABI collection count {count} ({minimum_entry_bytes}B min/entry) exceeds {remaining} remaining bytes"
    )]
    CollectionCountExceedsRemainingBytes {
        count: usize,
        minimum_entry_bytes: usize,
        remaining: usize,
    },
}
