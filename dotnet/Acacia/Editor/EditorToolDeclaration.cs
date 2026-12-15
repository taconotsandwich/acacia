using System.Text.Json.Serialization;

namespace Acacia.Editor;

internal sealed record EditorToolDeclaration(
    string Id,
    string DisplayName,
    IReadOnlyList<string> Dimensions,
    string Icon,
    int Order,
    [property: System.Text.Json.Serialization.JsonIgnore(
        Condition = System.Text.Json.Serialization.JsonIgnoreCondition.WhenWritingNull
    )]
        string? ComponentTarget,
    [property: JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingDefault)] bool Engine
);
