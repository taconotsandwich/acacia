using System.Text.Json;
using System.Text.Json.Serialization;
using Acacia.Editor.Inspection;
using Acacia.Editor.Settings;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;

namespace Acacia.Editor;

internal sealed record ShortcutDeclaration(
    string CommandId,
    string Shortcut,
    [property: JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] string? Context
);
