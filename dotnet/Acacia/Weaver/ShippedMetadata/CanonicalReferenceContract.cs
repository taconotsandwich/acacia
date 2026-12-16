namespace Acacia.Weaver.ShippedMetadata;

internal sealed record CanonicalReferenceContract(
    string DeclaredType,
    IReadOnlyList<CanonicalReferenceImplementer> Implementers
);
