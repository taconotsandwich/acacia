namespace Acacia.Editor.Windows;

public sealed record EditorWindowDescriptor(
    string Id,
    string DisplayName,
    string Category,
    DockArea DefaultDockArea,
    EditorWindowInstances Instances = EditorWindowInstances.Single,
    IReadOnlyList<EditorWindowOpens>? Opens = null
);
