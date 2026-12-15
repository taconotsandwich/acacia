using System.Text.Json.Serialization;

namespace Acacia.Editor;

internal sealed record NodeCreationDeclaration(
    string Id,
    string MenuPath,
    string DisplayName,
    string Dimension,
    IReadOnlyList<ComponentTypeDeclaration> Components,
    string IconId,
    int Order,
    string Placement,
    [property: JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] string? CommandId
);
