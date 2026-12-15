using System.Text.Json.Serialization;

namespace Acacia.Weaver.ShippedMetadata;

internal sealed record CanonicalAssemblyMetadata(
    IReadOnlyList<CanonicalTypeMetadata> ScriptTypes,
    IReadOnlyList<CanonicalTypeMetadata> ReferenceTypes,
    IReadOnlyList<CanonicalReferenceContract> ReferenceContracts
);
