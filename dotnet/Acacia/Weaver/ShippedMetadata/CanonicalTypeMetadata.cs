using System.Text.Json.Serialization;

namespace Acacia.Weaver.ShippedMetadata;

internal sealed record CanonicalTypeMetadata(
    string FullName,
    ulong TypeId,
    IReadOnlyList<CanonicalFixedField> FixedFields,
    IReadOnlyList<CanonicalDynamicField> DynamicFields,
    IReadOnlyList<CanonicalAggregateField> AggregateFields,
    CanonicalStructLayout Layout,
    ulong LayoutFingerprint,
    ulong NetworkSchemaId,
    byte[] LayoutSignature,
    string WovenFieldTable,
    IReadOnlyDictionary<string, uint> FieldIds,
    bool IsReferenceType
);
