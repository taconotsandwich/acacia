using Acacia.Editor.Assets;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;

namespace Acacia.Editor.Authoring;

public enum AssetPreviewState
{
    /// <summary>Not done yet: the editor polls on every tick.</summary>
    Pending,

    /// <summary>Done: the panel shows the answer's text. An empty detail shows the provider's name instead.</summary>
    Ready,
}
