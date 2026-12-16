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
