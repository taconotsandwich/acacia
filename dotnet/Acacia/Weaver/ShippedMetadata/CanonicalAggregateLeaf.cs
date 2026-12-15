using System.Text.Json.Serialization;

namespace Acacia.Weaver.ShippedMetadata;

internal sealed record CanonicalAggregateLeaf(
    string Path,
    byte Tag,
    CanonicalReferenceContract? ReferenceContract,
    IReadOnlyList<string> FormerNames
)
{
    internal string[] PathSegments { get; } = Path.Split('.');
}
