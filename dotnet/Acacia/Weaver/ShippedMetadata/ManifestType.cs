using System.Text.Json.Serialization;

namespace Acacia.Weaver.ShippedMetadata;

internal sealed class ManifestType
{
    [JsonPropertyName("fullName")]
    public string? FullName { get; init; }

    [JsonPropertyName("typeId")]
    [JsonRequired]
    public ulong TypeId { get; init; }

    [JsonPropertyName("factoryEligible")]
    public bool? FactoryEligible { get; init; }

    [JsonPropertyName("fixedFields")]
    public ManifestFixedField[]? FixedFields { get; init; }

    [JsonPropertyName("dynamicFields")]
    public ManifestDynamicField[]? DynamicFields { get; init; }

    [JsonPropertyName("aggregateFields")]
    public ManifestAggregateField[]? AggregateFields { get; init; }
}
