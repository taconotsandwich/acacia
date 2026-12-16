using Acacia.Editor.Windows;

namespace Acacia.Editor;

// Capture and Restore are the window's tree codec; their delegates belong to one plugin load.
internal sealed record EditorWindowEntry(
    Type WindowType,
    Func<EditorWindow>? Create,
    Func<EditorWindow, byte[]> Capture,
    Action<EditorWindow, byte[]> Restore,
    EditorWindowDescriptor? Descriptor
);
