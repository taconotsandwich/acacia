using System.Text.Json.Serialization;

namespace Acacia.Weaver.ShippedMetadata;

internal sealed record CanonicalAggregateField(
    string Name,
    IReadOnlyList<string> MemberPath,
    string TypeName,
    bool IsValueType
);
