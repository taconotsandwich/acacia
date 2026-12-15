using System.Reflection;
using Acacia.Editor.Assets;
using Acacia.Editor.Authoring;
using Acacia.Editor.Build;
using Acacia.Editor.Settings;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine.Serialization;

namespace Acacia.Editor;

// Capture and Restore are the window's tree codec; their delegates belong to one plugin load.
internal sealed record EditorWindowEntry(
    Type WindowType,
    Func<EditorWindow>? Create,
    Func<EditorWindow, byte[]> Capture,
    Action<EditorWindow, byte[]> Restore,
    EditorWindowDescriptor? Descriptor
);
