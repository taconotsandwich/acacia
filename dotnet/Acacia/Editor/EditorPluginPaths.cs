using System.Text.Json;
using System.Text.Json.Serialization;
using Acacia.Editor.Authoring;
using Acacia.Editor.Inspection;
using Acacia.Editor.Settings;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;

namespace Acacia.Editor;

/// <summary>
/// The editor assemblies a startup session loads after Acacia.Editor: the
/// configured plugin packages, then the open project's script assembly; and
/// the engine packages the project enables, whose editor surfaces it shows.
/// </summary>
internal sealed record EditorPluginPaths(
    IReadOnlyList<string> Packages,
    string? Project,
    IReadOnlyList<string> EnginePackages,
    EditorWindowStateLocation? State = null
)
{
    public static EditorPluginPaths None { get; } = new(Array.Empty<string>(), null, Array.Empty<string>());

    public IReadOnlyList<string> All => Project is null ? Packages : [.. Packages, Project];
}
