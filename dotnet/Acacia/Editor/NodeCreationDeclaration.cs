using System.Text.Json;
using System.Text.Json.Serialization;
using Acacia.Editor.Inspection;
using Acacia.Editor.Settings;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;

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
