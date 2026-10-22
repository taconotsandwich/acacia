using Acacia.Editor.Windows;

namespace Acacia.Editor;

/// <summary>Declares a dockable window without constructing it at discovery.</summary>
[AttributeUsage(AttributeTargets.Class, Inherited = false)]
public sealed class EditorWindowAttribute : Attribute
{
    public EditorWindowAttribute(string id) => Id = id;

    public string Id { get; }

    public string Title { get; set; } = string.Empty;

    public string Category { get; set; } = "General";

    public DockArea Dock { get; set; } = DockArea.Right;

    public EditorWindowInstances Instances { get; set; } = EditorWindowInstances.Single;
}
