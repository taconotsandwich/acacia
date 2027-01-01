namespace Acacia.Editor.Windows;

/// <summary>Declares a dockable window without constructing it at discovery.</summary>
[AttributeUsage(AttributeTargets.Class, Inherited = false)]
public sealed class EditorWindowAttribute : Attribute
{
    public EditorWindowAttribute(string id) => Id = id;

    public string Id { get; }

    /// <summary>The window's name in menus and, until the window sets its own title, on its tab.</summary>
    public string DisplayName { get; set; } = string.Empty;

    public string Category { get; set; } = "General";

    public DockArea Dock { get; set; } = DockArea.Right;

    public EditorWindowInstances Instances { get; set; } = EditorWindowInstances.Single;

    /// <summary>
    /// The assets this window opens from the asset browser, each as
    /// <c>"DataType|extension|order"</c>: the extension has no dot, and the
    /// lowest order opens an asset several windows declare. An attribute
    /// argument must be a constant, so an entry cannot be an
    /// <see cref="EditorWindowOpens"/>.
    /// </summary>
    public string[] Opens { get; set; } = [];
}
