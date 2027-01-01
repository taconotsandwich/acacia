using System.Numerics;
using Acacia.Editor.Authoring;
using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.Cameras3D;
using Acacia.Engine.Input;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering3D;

public static class ToolFixture
{
    internal static void Log(string message) => System.IO.File.AppendAllText(MARKER, message + "\n");
}

[EditorTool("fixture.tool.drag", DisplayName = "Drag", Icon = "assets/icons/drag.png")]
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

[EditorTool("fixture.tool.escape", DisplayName = "Escape", Icon = "assets/icons/escape.png")]
public sealed class EscapeTool : EditorTool
{
    protected override ToolResponse OnKey(in ToolKeyEvent e)
    {
        ToolFixture.Log("escape:key:" + e.Key);
        return e.Key == Key.Escape ? ToolResponse.Handled : ToolResponse.Ignored;
    }

    protected override void OnWillBeDeactivated() => ToolFixture.Log("escape:deactivated");
}

[EditorTool("fixture.tool.ignore", DisplayName = "Ignore", Icon = "assets/icons/ignore.png")]
public sealed class IgnoreTool : EditorTool
{
    protected override ToolResponse OnPointer(in ToolPointerEvent e)
    {
        ToolFixture.Log("ignore:" + e.Phase);
        return ToolResponse.Ignored;
    }
}

[EditorTool("fixture.tool.camera", DisplayName = "Camera", Icon = "assets/icons/camera.png", ComponentTarget = typeof(Camera3D))]
public sealed class CameraTool : EditorTool
{
    protected override void OnActivated() => ToolFixture.Log("camera:activated");

    protected override void OnWillBeDeactivated() => ToolFixture.Log("camera:deactivated");
}

[EditorTool("fixture.tool.unavailable", DisplayName = "Unavailable", Icon = "assets/icons/unavailable.png")]
public sealed class UnavailableTool : EditorTool
{
    protected override bool IsAvailable() => Selection.Nodes.Count < 0;
}

[EditorTool("fixture.tool.scope", DisplayName = "Scoped Drag", Icon = "assets/icons/drag.png")]
public sealed class ScopedDragTool : EditorTool
{
    private Acacia.Editor.Undo.OperationScope? scope;
    private int moves;

    protected override ToolResponse OnPointer(in ToolPointerEvent e)
    {
        switch (e.Phase)
        {
            case ToolPointerPhase.Down:
                scope = Acacia.Editor.Undo.EditorUndo.BeginOperationScope("Scoped drag");
                return ToolResponse.Captured;
            case ToolPointerPhase.Drag:
                WorldNodes.Rename(Selection.Active!.Value, "scoped " + ++moves);
                return ToolResponse.Handled;
            case ToolPointerPhase.Up:
                End();
                return ToolResponse.Handled;
            default:
                return ToolResponse.Ignored;
        }
    }

    protected override ToolResponse OnKey(in ToolKeyEvent e) =>
        throw new System.InvalidOperationException("Captured gesture fixture failure.");

    protected override void OnWillBeDeactivated() => End();

    private void End()
    {
        var previous = scope;
        scope = null;
        previous?.Complete();
    }
}
