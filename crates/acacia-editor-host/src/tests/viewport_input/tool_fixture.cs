using System.Numerics;
using Acacia.Editor.Authoring;
using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.Cameras3D;
using Acacia.Engine.Mathematics;

public static class ToolFixture
{
    internal static void Log(string message) => System.IO.File.AppendAllText(MARKER, message + "\n");
}

[EditorTool("fixture.tool.drag", Name = "Drag", Icon = "assets/icons/drag.png")]
public sealed class DragTool : EditorTool
{
    private int drags;

    protected override void OnActivated() => ToolFixture.Log("drag:activated");

    protected override ToolResponse OnPointer(in ToolPointerEvent e)
    {
        ToolFixture.Log("drag:" + e.Phase);
        switch (e.Phase)
        {
            case ToolPointerPhase.Down:
                return ToolResponse.Captured;
            case ToolPointerPhase.Drag:
                drags++;
                WorldNodes.Rename(Selection.Active!.Value, "dragged " + drags);
                return ToolResponse.Handled;
            case ToolPointerPhase.Up:
                return ToolResponse.Handled;
            default:
                return ToolResponse.Ignored;
        }
    }

    protected override ToolResponse OnKey(in ToolKeyEvent e)
    {
        ToolFixture.Log("drag:key:" + e.Key + ":" + e.Pressed);
        return e.Key == Key.Space ? ToolResponse.Handled : ToolResponse.Ignored;
    }

    protected override void OnDraw(ToolDrawContext draw) => draw.Line(Vector3.Zero, Vector3.UnitX, Color.Red);

    protected override void OnWillBeDeactivated() => ToolFixture.Log("drag:deactivated");
}

[EditorTool("fixture.tool.ignore", Name = "Ignore", Icon = "assets/icons/ignore.png")]
public sealed class IgnoreTool : EditorTool
{
    protected override ToolResponse OnPointer(in ToolPointerEvent e)
    {
        ToolFixture.Log("ignore:" + e.Phase);
        return ToolResponse.Ignored;
    }
}

[EditorTool("fixture.tool.camera", Name = "Camera", Icon = "assets/icons/camera.png", ComponentTarget = typeof(Camera3D))]
public sealed class CameraTool : EditorTool
{
    protected override void OnActivated() => ToolFixture.Log("camera:activated");

    protected override void OnWillBeDeactivated() => ToolFixture.Log("camera:deactivated");
}

[EditorTool("fixture.tool.unavailable", Name = "Unavailable", Icon = "assets/icons/unavailable.png")]
public sealed class UnavailableTool : EditorTool
{
    public override bool IsAvailable() => Selection.Nodes.Count < 0;
}
