using System.ComponentModel;
using Acacia.Editor.Assets;
using Acacia.Editor.Authoring;
using Acacia.Editor.Build;
using Acacia.Editor.Settings;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;
using Acacia.Engine.Serialization;

namespace Acacia.Editor;

/// <summary>Base of the class the source generator emits for an editor assembly.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public abstract class EditorDeclarationSource
{
    public abstract void Declare(EditorDeclarationTable table);
}
