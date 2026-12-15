using Acacia.Editor.Assets;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;

namespace Acacia.Editor.Authoring;

/// <summary>
/// A viewport tool a plugin adds to the toolbar, as its
/// <see cref="EditorToolAttribute"/> declares it. <paramref name="Icon"/> is a
/// project asset path such as <c>assets/icons/paint.png</c>, as a script icon
/// is given. <paramref name="ComponentTarget"/> is the descriptor key of the
/// component the tool works on, such as <c>acacia.render3d.Camera3D</c>. The
/// built-in tools (<c>select</c>, <c>move</c>, <c>rotate</c>, <c>scale</c>)
/// belong to the editor and are not declared.
/// </summary>
public sealed record EditorToolDescriptor(
    string Id,
    string DisplayName,
    EditorTargetDimensions Dimensions,
    string Icon,
    int Order,
    string? ComponentTarget = null
)
{
    internal bool Engine { get; init; }
}
