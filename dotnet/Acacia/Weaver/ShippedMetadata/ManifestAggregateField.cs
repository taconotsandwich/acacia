using System.Text.Json.Serialization;

namespace Acacia.Weaver.ShippedMetadata;

internal sealed class ManifestAggregateField
{
    [JsonPropertyName("name")]
    public string? Name { get; init; }

    [JsonPropertyName("memberPath")]
    public string[]? MemberPath { get; init; }

    [JsonPropertyName("typeName")]
    public string? TypeName { get; init; }

    [JsonPropertyName("isValueType")]
    [JsonRequired]
    public bool IsValueType { get; init; }
}
