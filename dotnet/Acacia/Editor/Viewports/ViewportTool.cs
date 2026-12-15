using Acacia.Editor.World;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;

namespace Acacia.Editor.Viewports;

/// <summary>
/// A viewport tool, by id: one of the built-in tools below or the id a plugin
/// declares for its tool.
/// </summary>
public readonly record struct ViewportTool(string Id)
{
    public static ViewportTool Select => new("select");

    public static ViewportTool Move => new("move");

    public static ViewportTool Rotate => new("rotate");

    public static ViewportTool Scale => new("scale");

    public static ViewportTool Universal => new("universal");

    public static ViewportTool Rect => new("rect");

    public override string ToString() => Id ?? string.Empty;
}
