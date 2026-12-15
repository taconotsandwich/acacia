using System.Text.Json.Serialization;

namespace Acacia.Weaver;

internal sealed record CanonicalReferenceContract(
    string DeclaredType,
    IReadOnlyList<CanonicalReferenceImplementer> Implementers);
