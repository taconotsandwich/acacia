using System.Text.Json;
using System.Text.Json.Serialization;

namespace Acacia.Weaver.ShippedMetadata;

internal sealed class ManifestDynamicField
{
    [JsonPropertyName("name")]
    public string? Name { get; init; }

    [JsonPropertyName("kind")]
    [JsonRequired]
    public int Kind { get; init; }

    [JsonPropertyName("elementTag")]
    [JsonRequired]
    public int ElementTag { get; init; }

    [JsonPropertyName("keyTag")]
    [JsonRequired]
    public int KeyTag { get; init; }

    [JsonPropertyName("valueTag")]
    [JsonRequired]
    public int ValueTag { get; init; }

    [JsonPropertyName("replicated")]
    [JsonRequired]
    public bool Replicated { get; init; }

    [JsonPropertyName("predict")]
    [JsonRequired]
    public bool Predict { get; init; }

    [JsonPropertyName("interpolate")]
    [JsonRequired]
    public bool Interpolate { get; init; }

    [JsonPropertyName("hasInitializer")]
    [JsonRequired]
    public bool HasInitializer { get; init; }

    [JsonPropertyName("defaultValue")]
    public JsonElement DefaultValue { get; init; }

    [JsonPropertyName("memberPath")]
    public string[]? MemberPath { get; init; }

    [JsonPropertyName("formerNames")]
    public string[]? FormerNames { get; init; }

    [JsonPropertyName("referenceContract")]
    public ManifestReferenceContract? ReferenceContract { get; init; }

    [JsonPropertyName("elementLayout")]
    public ManifestAggregateLeaf[]? ElementLayout { get; init; }

    [JsonPropertyName("keyLayout")]
    public ManifestAggregateLeaf[]? KeyLayout { get; init; }

    [JsonPropertyName("valueLayout")]
    public ManifestAggregateLeaf[]? ValueLayout { get; init; }
}
