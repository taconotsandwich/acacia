using System.Text.Json.Serialization;

namespace Acacia.Weaver;

internal sealed record CanonicalAssemblyMetadata(
    IReadOnlyList<CanonicalTypeMetadata> ScriptTypes,
    IReadOnlyList<CanonicalTypeMetadata> ReferenceTypes,
    IReadOnlyList<CanonicalReferenceContract> ReferenceContracts);
