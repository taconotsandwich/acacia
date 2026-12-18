using Acacia.Editor.Authoring;
using Acacia.Engine.Cameras3D;
using Acacia.Engine.Rendering3D;

namespace Acacia.Editor.Tests;

[EditorTool(
    Id,
    Name = "Declared",
    Icon = "assets/icons/declared.png",
    ComponentTarget = typeof(Camera3D),
    Order = 4,
    Dimensions = EditorTargetDimensions.D3
)]
public sealed class DeclaredTool : EditorTool
{
    public const string Id = "acacia.tests.tool.declared";
}
