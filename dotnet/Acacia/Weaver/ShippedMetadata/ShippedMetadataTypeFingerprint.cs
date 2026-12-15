using System.Text.Json.Serialization;

namespace Acacia.Weaver;

public sealed record ShippedMetadataTypeFingerprint(
    string FullName,
    ulong TypeId,
    ulong LayoutFingerprint,
    ulong NetworkSchemaId,
    bool IsReferenceType);
