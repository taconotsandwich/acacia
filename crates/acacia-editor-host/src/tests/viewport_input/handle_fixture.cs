using System.Globalization;
using System.Numerics;
using Acacia.Editor.Authoring;
using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.Gizmos;
using Acacia.Engine.Mathematics;

public static class HandleFixture
{
    internal static void Log(string message) => System.IO.File.AppendAllText(MARKER, message + "\n");
}

[EditorTool("fixture.handles.move3d", DisplayName = "Move Handle 3D", Icon = "assets/icons/move.png")]
public sealed class MoveHandle3DTool : EditorTool
{
    private Vector3 _localField = Vector3.Zero;

    protected override void OnDraw(ToolDrawContext draw)
    {
        if (Selection.Active is not { } node)
            return;
        var pose = WorldNodes.GetTransform3D(node);
        // Handle 1: labelled 3D free-move (snaps)
        draw.Handle(ToolHandle.FreeMove3D(1, pose.Position, label: "Move Node Handle", snap: true));
        // Handle 2: unlabelled 3D axis slider (uses tool display name fallback, no snap)
        draw.Handle(ToolHandle.AxisSlider(2, pose.Position + new Vector3(0, 2, 0), Vector3.UnitX, snap: false));
        // Handle 3: overlapping free-move at the exact same position as Handle 1
        draw.Handle(ToolHandle.FreeMove3D(3, pose.Position, label: "Overlapped"));
        // Handle 4: 3D button off to the side
        draw.Handle(ToolHandle.Button3D(4, new Vector3(-2, 0, 0), 14f, GizmoMarkerShape.Dot));
        // Handle 5: 2D free-move handle (must be ignored in 3D views)
        draw.Handle(ToolHandle.FreeMove2D(5, new Vector2(0, -2)));
    }

    protected override void OnHandle(in ToolHandleEvent e)
    {
        var inv = CultureInfo.InvariantCulture;
        switch (e.Value)
        {
            case ToolHandleValue.Position3D p:
                HandleFixture.Log(
                    string.Format(inv, "h:{0}:{1}:{2:F2},{3:F2},{4:F2}", e.Id, e.Phase, p.Value.X, p.Value.Y, p.Value.Z)
                );
                if (e.Phase == ToolHandlePhase.Cancelled)
                {
                    _localField = p.Value;
                    HandleFixture.Log(
                        string.Format(
                            inv,
                            "restored:{0:F2},{1:F2},{2:F2}",
                            _localField.X,
                            _localField.Y,
                            _localField.Z
                        )
                    );
                    return;
                }
                if (e.Phase == ToolHandlePhase.Changed && Selection.Active is { } node)
                {
                    _localField = p.Value;
                    var pose = WorldNodes.GetTransform3D(node);
                    var nextPos = e.Id == 2 ? p.Value - new Vector3(0, 2, 0) : p.Value;
                    WorldNodes.SetTransform3D(node, new NodePose3D(nextPos, pose.Rotation, pose.Scale));
                }
                break;
            case ToolHandleValue.Button:
                HandleFixture.Log($"h:{e.Id}:{e.Phase}:Button");
                break;
        }
    }

    protected override ToolResponse OnPointer(in ToolPointerEvent e)
    {
        HandleFixture.Log($"ptr:{e.Phase}");
        return ToolResponse.Ignored;
    }

    protected override void OnWillBeDeactivated() => HandleFixture.Log("deactivated");
}

[EditorTool("fixture.handles.clamp", DisplayName = "Clamp Handle", Icon = "assets/icons/clamp.png")]
public sealed class ClampHandleTool : EditorTool
{
    private Vector3 _pos = new(1f, 0f, 0f);

    protected override void OnDraw(ToolDrawContext draw)
    {
        draw.Handle(ToolHandle.FreeMove3D(10, _pos, snap: false));
    }

    protected override void OnHandle(in ToolHandleEvent e)
    {
        if (e.Value is ToolHandleValue.Position3D p)
        {
            var inv = CultureInfo.InvariantCulture;
            HandleFixture.Log(string.Format(inv, "clamp:{0}:{1:F2}", e.Phase, p.Value.X));
            if (e.Phase == ToolHandlePhase.Changed)
            {
                // Deliberately clamp X to <= 1.5; subsequent drag values must not drift.
                _pos = new Vector3(MathF.Min(p.Value.X, 1.5f), p.Value.Y, p.Value.Z);
            }
        }
    }
}

[EditorTool("fixture.handles.disappear", DisplayName = "Disappearing Handle", Icon = "assets/icons/vanish.png")]
public sealed class DisappearingHandleTool : EditorTool
{
    private bool _show = true;

    protected override void OnDraw(ToolDrawContext draw)
    {
        if (_show)
            draw.Handle(ToolHandle.FreeMove3D(20, Vector3.Zero, snap: false));
    }

    protected override void OnHandle(in ToolHandleEvent e)
    {
        if (e.Value is ToolHandleValue.Position3D p)
        {
            var inv = CultureInfo.InvariantCulture;
            HandleFixture.Log(string.Format(inv, "vanish:{0}:{1:F2}", e.Phase, p.Value.X));
            if (e.Phase == ToolHandlePhase.Changed && Selection.Active is { } node)
            {
                var pose = WorldNodes.GetTransform3D(node);
                WorldNodes.SetTransform3D(node, new NodePose3D(p.Value, pose.Rotation, pose.Scale));
                _show = false;
            }
        }
    }
}

[EditorTool("fixture.handles.throw", DisplayName = "Throwing Handle", Icon = "assets/icons/throw.png")]
public sealed class ThrowingHandleTool : EditorTool
{
    private bool _shouldThrow = true;

    protected override void OnDraw(ToolDrawContext draw)
    {
        if (Selection.Active is not { } node)
            return;
        var pose = WorldNodes.GetTransform3D(node);
        draw.Handle(ToolHandle.FreeMove3D(30, pose.Position, label: "Throw Drag", snap: false));
    }

    protected override void OnHandle(in ToolHandleEvent e)
    {
        if (
            e.Phase == ToolHandlePhase.Changed
            && e.Value is ToolHandleValue.Position3D p
            && Selection.Active is { } node
        )
        {
            var pose = WorldNodes.GetTransform3D(node);
            WorldNodes.SetTransform3D(node, new NodePose3D(p.Value, pose.Rotation, pose.Scale));
            if (_shouldThrow)
            {
                _shouldThrow = false;
                throw new InvalidOperationException("Boom in OnHandle");
            }
        }
    }
}

[EditorTool("fixture.handles.duplicate", DisplayName = "Duplicate Handle", Icon = "assets/icons/dup.png")]
public sealed class DuplicateHandleTool : EditorTool
{
    protected override void OnDraw(ToolDrawContext draw)
    {
        draw.Handle(ToolHandle.FreeMove3D(777, Vector3.Zero));
        draw.Handle(ToolHandle.Button3D(777, Vector3.UnitX));
    }
}

[EditorTool("fixture.handles.2d", DisplayName = "Handle 2D", Icon = "assets/icons/move2d.png")]
public sealed class Handle2DTool : EditorTool
{
    protected override void OnDraw(ToolDrawContext draw)
    {
        if (Selection.Active is not { } node)
            return;
        var pose = WorldNodes.GetTransform2D(node);
        // 2D handle works in 2D views
        draw.Handle(
            ToolHandle.FreeMove2D(40, pose.Position, sizePx: 10f, shape: GizmoMarkerShape.Square, label: "Move 2D")
        );
        // 3D handle must be ignored in 2D views
        draw.Handle(ToolHandle.FreeMove3D(41, new Vector3(0, 2, 0)));
    }

    protected override void OnHandle(in ToolHandleEvent e)
    {
        if (e.Value is ToolHandleValue.Position2D p)
        {
            var inv = CultureInfo.InvariantCulture;
            HandleFixture.Log(string.Format(inv, "2d:{0}:{1}:{2:F2},{3:F2}", e.Id, e.Phase, p.Value.X, p.Value.Y));
            if (e.Phase == ToolHandlePhase.Changed && Selection.Active is { } node)
            {
                var pose = WorldNodes.GetTransform2D(node);
                WorldNodes.SetTransform2D(node, new NodePose2D(p.Value, pose.Rotation, pose.Scale));
            }
        }
    }

    protected override ToolResponse OnPointer(in ToolPointerEvent e)
    {
        HandleFixture.Log($"2dptr:{e.Phase}");
        return ToolResponse.Ignored;
    }
}

[EditorTool("fixture.handles.select_on_start", DisplayName = "Select On Start", Icon = "assets/icons/move.png")]
public sealed class SelectOnStartTool : EditorTool
{
    protected override void OnDraw(ToolDrawContext draw)
    {
        draw.Handle(ToolHandle.FreeMove3D(50, Vector3.Zero, snap: false));
        draw.Handle(ToolHandle.FreeMove3D(51, new Vector3(2, 0, 0), snap: false));
    }

    protected override void OnHandle(in ToolHandleEvent e)
    {
        if (e.Id == 51 && e.Phase == ToolHandlePhase.Started)
        {
            foreach (var root in WorldNodes.GetRootNodes())
            {
                if (root.Name == "Other")
                {
                    Selection.Set(root.Node);
                    break;
                }
            }
        }
    }
}
