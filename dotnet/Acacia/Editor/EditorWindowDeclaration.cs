using System.Text.Json;
using System.Text.Json.Serialization;
using Acacia.Editor.Authoring;
using Acacia.Editor.Inspection;
using Acacia.Editor.Settings;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;

namespace Acacia.Editor;

internal sealed record EditorWindowDeclaration(
    string Id,
    string Title,
    string Category,
    string DefaultDockArea,
    string Instances,
    IReadOnlyList<EditorWindowOpens> Opens
);
