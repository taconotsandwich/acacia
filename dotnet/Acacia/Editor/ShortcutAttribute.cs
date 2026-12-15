using System.Reflection;
using Acacia.Editor.Assets;
using Acacia.Editor.Authoring;
using Acacia.Editor.Build;
using Acacia.Editor.Settings;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine.Serialization;

namespace Acacia.Editor;

/// <summary>
/// Declares a static method as the command <see cref="Id"/> and binds
/// <see cref="Shortcut"/> to it. With a <see cref="Context"/> window type the
/// chord runs the command only while a window of that type has focus.
/// </summary>
[AttributeUsage(AttributeTargets.Method, AllowMultiple = false)]
public sealed class ShortcutAttribute : Attribute
{
    public ShortcutAttribute(string id, string shortcut)
    {
        Id = id;
        Shortcut = shortcut;
    }

    /// <summary>The command id.</summary>
    public string Id { get; }

    /// <summary>The chord, as in <c>Ctrl+Shift+B</c>, <c>F5</c> or <c>Tab</c>.</summary>
    public string Shortcut { get; }

    /// <summary>An <see cref="EditorWindow"/> subclass the chord is limited to.</summary>
    public Type? Context { get; set; }
}
