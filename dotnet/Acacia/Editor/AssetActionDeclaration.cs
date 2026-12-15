using System.Text.Json.Serialization;

namespace Acacia.Editor;

internal sealed record AssetActionDeclaration(
    string Id,
    string MenuPath,
    string DisplayName,
    IReadOnlyList<string> Extensions,
    string IconId,
    int Order,
    [property: JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] string? CommandId
);
