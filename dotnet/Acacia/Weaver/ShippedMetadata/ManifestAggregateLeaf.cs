using System.Text.Json.Serialization;

namespace Acacia.Weaver.ShippedMetadata;

internal sealed class ManifestAggregateLeaf
{
    [JsonPropertyName("path")]
    public string? Path { get; init; }

    [JsonPropertyName("tag")]
    [JsonRequired]
    public int Tag { get; init; }

    [JsonPropertyName("referenceContract")]
    public ManifestReferenceContract? ReferenceContract { get; init; }

    [JsonPropertyName("formerNames")]
    public string[]? FormerNames { get; init; }
}
