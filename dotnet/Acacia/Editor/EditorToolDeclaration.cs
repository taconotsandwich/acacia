using System.Text.Json;
using System.Text.Json.Serialization;
using Acacia.Editor.Inspection;
using Acacia.Editor.Settings;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;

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
