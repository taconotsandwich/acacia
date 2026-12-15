using System.Text.Json.Serialization;

namespace Acacia.Weaver;

internal sealed record CanonicalAggregateField(
    string Name,
    IReadOnlyList<string> MemberPath,
    string TypeName,
    bool IsValueType);
