use core::fmt;

#[derive(Debug, Clone, Copy)]
enum ReadContext<'a> {
    Label(&'static str),
    NodeName(Uuid),
    NodeTransform { node: Uuid, kind: Option<u8> },
    NodeDimension(Uuid),
    NodeScripts(Uuid),
    NodeInstance(Uuid),
    NodeOverrides(Uuid),
    NodeComponentDescriptorType { node: Uuid, descriptor: usize },
    NodeComponent { node: Uuid, type_name: &'a str },
}

#[derive(Debug)]
enum ReadContextIssue {
    Binary(acacia_binary::BinaryError),
    Value(acacia_binary::ValueError),
    EntryUtf8 {
        index: u32,
        error: core::str::Utf8Error,
    },
    Static(&'static str),
    AbsentEntry { index: u32 },
    PresentEntryAbsent,
}

#[cfg(feature = "node-references")]
#[derive(Debug, Clone, Copy)]
enum ReferenceSite<'a> {
    EntryCount,
    Rid,
    TypeId { rid: u64 },
    FixedPayloadLength { rid: u64 },
    DynamicFieldCount { rid: u64 },
    FixedPayload { rid: u64 },
    FieldNameLength { rid: u64, field: u32 },
    FieldDataLength { rid: u64, field: u32 },
    FieldName { rid: u64, field: u32 },
    FieldPayload {
        rid: u64,
        field: u32,
        name: &'a str,
    },
}

#[cfg(feature = "node-references")]
#[derive(Debug)]
enum ReferenceFault<'a> {
    ZeroEntries,
    RidOutOfRange { at: usize, rid: u64 },
    RidsNotSorted { at: usize },
    TypeIdZero { at: usize, rid: u64 },
    NotAddressable { at: usize, site: ReferenceSite<'a> },
    NameNotUtf8 {
        at: usize,
        rid: u64,
        field: u32,
        error: core::str::Utf8Error,
    },
    EmptyName { at: usize, rid: u64 },
    NamesNotSorted { at: usize, rid: u64 },
    Validation {
        at: usize,
        rid: u64,
        error: String,
    },
    TrailingBytes { at: usize },
    RangeOverflow { at: usize, site: ReferenceSite<'a> },
    Truncated {
        at: usize,
        site: ReferenceSite<'a>,
        need: usize,
        have: usize,
    },
}

#[derive(Debug)]
enum ReadFault<'a> {
    Static(&'static str),
    UnknownFieldMaskBits {
        mask: u32,
    },
    DefaultTransformKindOutOfRange {
        kind: u32,
    },
    ParentIndexOutOfRange {
        node: Uuid,
        index: u32,
    },
    ReferenceDataOffsetExceedsEntryTable {
        reference_data_offset: usize,
        entry_table_offset: usize,
    },
    DerivedDataOffsetExceedsLength {
        offset: usize,
        len: usize,
    },
    Context {
        context: ReadContext<'a>,
        issue: ReadContextIssue,
    },
    #[cfg(any(not(feature = "dimension-3d"), not(feature = "dimension-2d")))]
    TransformSliceUnavailable {
        node: Uuid,
        kind: u8,
    },
    #[cfg(not(feature = "node-references"))]
    ReferencesUnavailable {
        len: usize,
    },
    UnsupportedTransformKind {
        node: Uuid,
        kind: u8,
    },
    ComponentCountNotAddressable {
        node: Uuid,
    },
    ComponentRangeOverflow {
        node: Uuid,
    },
    ComponentRangeExceedsCount {
        node: Uuid,
        start: usize,
        end: usize,
        count: usize,
    },
    DuplicateComponent {
        node: Uuid,
        type_name: &'a str,
    },
    ReferenceLengthNotAddressable {
        node: Uuid,
    },
    #[cfg(feature = "node-references")]
    ReferenceRangeOverflow {
        node: Uuid,
    },
    ReferenceRangeExceedsSection {
        node: Uuid,
    },
    NotAddressable {
        label: &'static str,
    },
    EndOverflow {
        label: &'static str,
    },
    SizeOverflow {
        label: &'static str,
    },
    NodeRecordExceedsTable {
        offset: usize,
    },
    ComponentTableExceedsData {
        end: usize,
        len: usize,
    },
    ExpectedBytes {
        expected: usize,
        label: &'static str,
    },
    BytePositionOverflow {
        label: &'static str,
    },
    LabelRangeOverflow {
        label: &'static str,
    },
    TruncatedLabel {
        at: usize,
        label: &'static str,
    },
    UnreadBytes {
        label: &'static str,
        count: usize,
    },
    EntryTableLengthMismatch {
        actual: usize,
        expected: usize,
    },
    EntryDataOffsetNotAddressable {
        offset: u32,
    },
    FinalEntryOffsetMismatch {
        actual: usize,
        expected: usize,
    },
    EntryOffsetsDecrease {
        first: usize,
        second: usize,
    },
    #[cfg(any(debug_assertions, feature = "authoring", all(test, feature = "std")))]
    UnreferencedEntry {
        index: usize,
    },
    #[cfg(feature = "node-references")]
    Reference {
        node: Option<Uuid>,
        fault: ReferenceFault<'a>,
    },
}

#[cfg(feature = "node-references")]
impl<'a> ReadFault<'a> {
    fn in_node_references(self, node: Uuid) -> Self {
        match self {
            Self::Reference { fault, .. } => Self::Reference {
                node: Some(node),
                fault,
            },
            fault => fault,
        }
    }
}

impl fmt::Display for ReadFault<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let write_context =
            |formatter: &mut fmt::Formatter<'_>, context: &ReadContext<'_>| match context {
                ReadContext::Label(label) => formatter.write_str(label),
                ReadContext::NodeName(node) => write!(formatter, "node {node} name"),
                ReadContext::NodeTransform { node, kind: None } => {
                    write!(formatter, "node {node} transform")
                }
                ReadContext::NodeTransform {
                    node,
                    kind: Some(kind),
                } => write!(formatter, "node {node} transform kind {kind}"),
                ReadContext::NodeDimension(node) => write!(formatter, "node {node} dimension"),
                ReadContext::NodeScripts(node) => write!(formatter, "node {node} scripts"),
                ReadContext::NodeInstance(node) => write!(formatter, "node {node} instance"),
                ReadContext::NodeOverrides(node) => write!(formatter, "node {node} overrides"),
                ReadContext::NodeComponentDescriptorType { node, descriptor } => {
                    write!(
                        formatter,
                        "node {node} component descriptor {descriptor} type"
                    )
                }
                ReadContext::NodeComponent { node, type_name } => {
                    write!(formatter, "node {node} component {type_name:?}")
                }
            };
        #[cfg(feature = "node-references")]
        let write_reference_site =
            |formatter: &mut fmt::Formatter<'_>, site: &ReferenceSite<'_>| match site {
                ReferenceSite::EntryCount => formatter.write_str("reference entry count"),
                ReferenceSite::Rid => formatter.write_str("reference RID"),
                ReferenceSite::TypeId { rid } => {
                    write!(formatter, "reference RID {rid} type ID")
                }
                ReferenceSite::FixedPayloadLength { rid } => {
                    write!(formatter, "reference RID {rid} fixed payload length")
                }
                ReferenceSite::DynamicFieldCount { rid } => {
                    write!(formatter, "reference RID {rid} dynamic field count")
                }
                ReferenceSite::FixedPayload { rid } => {
                    write!(formatter, "reference RID {rid} fixed payload")
                }
                ReferenceSite::FieldNameLength { rid, field } => write!(
                    formatter,
                    "reference RID {rid} dynamic field {field} name length"
                ),
                ReferenceSite::FieldDataLength { rid, field } => write!(
                    formatter,
                    "reference RID {rid} dynamic field {field} data length"
                ),
                ReferenceSite::FieldName { rid, field } => {
                    write!(formatter, "reference RID {rid} dynamic field {field} name")
                }
                ReferenceSite::FieldPayload { rid, field, name } => write!(
                    formatter,
                    "reference RID {rid} dynamic field {field} {name:?} payload"
                ),
            };

        match self {
            Self::Static(message) => formatter.write_str(message),
            Self::UnknownFieldMaskBits { mask } => write!(
                formatter,
                "field mask {mask:#010x} sets bits this reader does not know"
            ),
            Self::DefaultTransformKindOutOfRange { kind } => write!(
                formatter,
                "header default transform kind {kind} does not fit in a byte"
            ),
            Self::ParentIndexOutOfRange { node, index } => write!(
                formatter,
                "node {node} names parent index {index}, which is not a record in this file"
            ),
            Self::ReferenceDataOffsetExceedsEntryTable {
                reference_data_offset,
                entry_table_offset,
            } => write!(
                formatter,
                "reference_data_offset ({reference_data_offset}) exceeds entry_table_offset ({entry_table_offset})"
            ),
            Self::DerivedDataOffsetExceedsLength { offset, len } => write!(
                formatter,
                "derived data offset ({offset}) exceeds data length ({len})"
            ),
            Self::Context { context, issue } => {
                write_context(formatter, context)?;
                formatter.write_str(": ")?;
                match issue {
                    ReadContextIssue::Binary(error) => write!(formatter, "{error}"),
                    ReadContextIssue::Value(error) => write!(formatter, "{error}"),
                    ReadContextIssue::EntryUtf8 { index, error } => {
                        write!(formatter, "entry index {index} is not UTF-8: {error}")
                    }
                    ReadContextIssue::Static(message) => formatter.write_str(message),
                    ReadContextIssue::AbsentEntry { index } => write!(
                        formatter,
                        "absent payload must use u32::MAX, found entry index {index}"
                    ),
                    ReadContextIssue::PresentEntryAbsent => formatter
                        .write_str("present payload uses the absent u32::MAX sentinel"),
                }
            }
            #[cfg(any(not(feature = "dimension-3d"), not(feature = "dimension-2d")))]
            Self::TransformSliceUnavailable { node, kind } => write!(
                formatter,
                "node {node} transform kind {kind} requires the dimension-{kind}d engine slice"
            ),
            #[cfg(not(feature = "node-references"))]
            Self::ReferencesUnavailable { len } => write!(
                formatter,
                "file carries {len} bytes of serialized reference tables, which \
                 requires the node-references capability"
            ),
            Self::UnsupportedTransformKind { node, kind } => {
                write!(formatter, "node {node} has unsupported transform kind {kind}")
            }
            Self::ComponentCountNotAddressable { node } => {
                write!(formatter, "node {node} component count is not addressable")
            }
            Self::ComponentRangeOverflow { node } => {
                write!(formatter, "node {node} component range overflows")
            }
            Self::ComponentRangeExceedsCount {
                node,
                start,
                end,
                count,
            } => write!(
                formatter,
                "node {node} component range {start}..{end} exceeds component blob count {count}"
            ),
            Self::DuplicateComponent { node, type_name } => {
                write!(
                    formatter,
                    "node {node} contains duplicate component key {type_name:?}"
                )
            }
            Self::ReferenceLengthNotAddressable { node } => write!(
                formatter,
                "node {node} reference table length is not addressable"
            ),
            #[cfg(feature = "node-references")]
            Self::ReferenceRangeOverflow { node } => {
                write!(formatter, "node {node} reference range overflows")
            }
            Self::ReferenceRangeExceedsSection { node } => write!(
                formatter,
                "node {node} reference range exceeds reference-data section"
            ),
            Self::NotAddressable { label } => {
                write!(formatter, "{label} is not addressable on this platform")
            }
            Self::EndOverflow { label } => write!(formatter, "{label} end overflows"),
            Self::SizeOverflow { label } => write!(formatter, "{label} size overflows"),
            Self::NodeRecordExceedsTable { offset } => {
                write!(formatter, "node record at byte {offset} exceeds node table")
            }
            Self::ComponentTableExceedsData { end, len } => write!(
                formatter,
                "component table end {end} exceeds data length {len}"
            ),
            Self::ExpectedBytes { expected, label } => {
                write!(formatter, "expected {expected} bytes while reading {label}")
            }
            Self::BytePositionOverflow { label } => {
                write!(formatter, "byte position overflows while reading {label}")
            }
            Self::LabelRangeOverflow { label } => {
                write!(formatter, "{label} range overflows")
            }
            Self::TruncatedLabel { at, label } => {
                write!(formatter, "byte {at}: truncated {label}")
            }
            Self::UnreadBytes { label, count } => {
                write!(formatter, "{label} has {count} unread byte(s)")
            }
            Self::EntryTableLengthMismatch { actual, expected } => write!(
                formatter,
                "entry table has {actual} bytes, expected {expected}"
            ),
            Self::EntryDataOffsetNotAddressable { offset } => write!(
                formatter,
                "entry data offset {offset} is not addressable on this platform"
            ),
            Self::FinalEntryOffsetMismatch { actual, expected } => write!(
                formatter,
                "final entry offset is {actual}, expected data section length {expected}"
            ),
            Self::EntryOffsetsDecrease { first, second } => write!(
                formatter,
                "entry offsets {first} and {second} decrease"
            ),
            #[cfg(any(debug_assertions, feature = "authoring", all(test, feature = "std")))]
            Self::UnreferencedEntry { index } => {
                write!(formatter, "entry table contains unreferenced entry {index}")
            }
            #[cfg(feature = "node-references")]
            Self::Reference { node, fault } => {
                if let Some(node) = node {
                    write!(formatter, "node {node} references: ")?;
                }
                match fault {
                    ReferenceFault::ZeroEntries => {
                        formatter.write_str("byte 0: encoded reference table has zero entries")
                    }
                    ReferenceFault::RidOutOfRange { at, rid } => write!(
                        formatter,
                        "byte {at}: serialized reference RID {rid} is outside 1..={MAX_SERIALIZED_REFERENCE_ID}"
                    ),
                    ReferenceFault::RidsNotSorted { at } => write!(
                        formatter,
                        "byte {at}: serialized reference RIDs are duplicate or not strictly sorted"
                    ),
                    ReferenceFault::TypeIdZero { at, rid } => write!(
                        formatter,
                        "byte {at}: serialized reference RID {rid} has type ID zero"
                    ),
                    ReferenceFault::NotAddressable { at, site } => {
                        write!(formatter, "byte {at}: ")?;
                        write_reference_site(formatter, site)?;
                        formatter.write_str(" is not addressable")
                    }
                    ReferenceFault::NameNotUtf8 {
                        at,
                        rid,
                        field,
                        error,
                    } => write!(
                        formatter,
                        "byte {at}: reference RID {rid} dynamic field {field} name is not UTF-8: {error}"
                    ),
                    ReferenceFault::EmptyName { at, rid } => write!(
                        formatter,
                        "byte {at}: serialized reference RID {rid} has an empty dynamic field name"
                    ),
                    ReferenceFault::NamesNotSorted { at, rid } => write!(
                        formatter,
                        "byte {at}: serialized reference RID {rid} dynamic field names are duplicate or not strictly sorted"
                    ),
                    ReferenceFault::Validation { at, rid, error } => {
                        write!(formatter, "byte {at}: reference RID {rid}: {error}")
                    }
                    ReferenceFault::TrailingBytes { at } => write!(
                        formatter,
                        "byte {at}: serialized reference table contains trailing bytes"
                    ),
                    ReferenceFault::RangeOverflow { at, site } => {
                        write!(formatter, "byte {at}: ")?;
                        write_reference_site(formatter, site)?;
                        formatter.write_str(" range overflows")
                    }
                    ReferenceFault::Truncated {
                        at,
                        site,
                        need,
                        have,
                    } => {
                        write!(formatter, "byte {at}: truncated ")?;
                        write_reference_site(formatter, site)?;
                        write!(formatter, "; need {need} byte(s), have {have}")
                    }
                }
            }
        }
    }
}
