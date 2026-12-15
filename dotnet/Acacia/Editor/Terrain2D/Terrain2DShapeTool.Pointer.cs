using System.Numerics;
using Acacia.Editor.Authoring;
using Acacia.Editor.Viewports;
using Acacia.Engine.Terrain2D;

namespace Acacia.Editor;

public sealed partial class Terrain2DShapeTool
{
    protected override ToolResponse OnPointer(in ToolPointerEvent e)
    {
        if (e.Phase != ToolPointerPhase.Move && e.Button != ToolPointerButton.Primary)
            return ToolResponse.Ignored;
        pointer = e;
        if (node is null || !invertible || !TryLocal(e, out var local))
            return ToolResponse.Ignored;
        if (e.Phase == ToolPointerPhase.Move)
        {
            preview = Nearest(local, out _, out _, out var at) ? at : null;
            return ToolResponse.Handled;
        }
        if (e.Phase == ToolPointerPhase.Down)
            return BeginPointer(e, local);
        if (gesture == Gesture.None)
            return ToolResponse.Handled;
        if (e.Phase == ToolPointerPhase.Drag || e.Phase == ToolPointerPhase.Up)
            Drag(e, local);
        if (e.Phase == ToolPointerPhase.Up)
            EndGesture();
        return ToolResponse.Handled;
    }

    private ToolResponse BeginPointer(in ToolPointerEvent e, Vector2 local)
    {
        preview = null;
        down = local;
        for (int index = 0; index < points.Length; index++)
        {
            if (Vector2.Distance(Screen(points[index].Position), e.Position) > 8)
                continue;
            if (e.Modifiers.HasFlag(ToolModifiers.Shift))
            {
                Select(
                    selected.Contains(index) ? selected.Where(item => item != index).ToArray() : selected.Append(index)
                );
                if (!selected.Contains(index))
                    return ToolResponse.Handled;
            }
            else if (!selected.Contains(index))
                Select(new[] { index });
            handle = index;
            BeginGesture(Gesture.Points);
            return ToolResponse.Captured;
        }
        foreach (int index in selected)
        {
            var point = points[index];
            if (point.Mode == ShapeTangentMode.Linear)
                continue;
            foreach (bool left in new[] { true, false })
            {
                var tangent = left ? point.LeftTangent : point.RightTangent;
                if (Vector2.Distance(Screen(point.Position + tangent), e.Position) > 6)
                    continue;
                handle = index;
                leftHandle = left;
                BeginGesture(Gesture.Tangent);
                return ToolResponse.Captured;
            }
        }
        if (Nearest(local, out int segment, out float t, out _))
        {
            BeginGesture(Gesture.Points);
            int end = (segment + 1) % points.Length;
            ShapeOutline.Split(points[segment], points[end], t, out var start, out var inserted, out var finish);
            var next = points.ToList();
            next[segment] = start;
            next[end] = finish;
            next.Insert(segment + 1, inserted);
            handle = segment + 1;
            Write(next.ToArray());
            Select(new[] { handle });
            dragPoints = points.ToArray();
            return ToolResponse.Captured;
        }
        boxStart = boxEnd = e.Position;
        boxSelection = e.Modifiers.HasFlag(ToolModifiers.Shift) ? selected.ToArray() : Array.Empty<int>();
        Select(boxSelection);
        gesture = Gesture.Box;
        return ToolResponse.Captured;
    }

    private void Drag(in ToolPointerEvent e, Vector2 local)
    {
        if (gesture == Gesture.Box)
        {
            boxEnd = e.Position;
            var min = Vector2.Min(boxStart, boxEnd);
            var max = Vector2.Max(boxStart, boxEnd);
            Select(
                boxSelection.Concat(
                    Enumerable
                        .Range(0, points.Length)
                        .Where(index =>
                        {
                            var screen = Screen(points[index].Position);
                            return screen.X >= min.X && screen.X <= max.X && screen.Y >= min.Y && screen.Y <= max.Y;
                        })
                )
            );
            return;
        }
        var original = dragPoints!;
        var next = original.ToArray();
        var delta = local - down;
        if (delta.LengthSquared() == 0)
        {
            Write(next);
            return;
        }
        var snap = new Viewport(new ViewportId("world")).SnapSettings;
        if (snap.Enabled && float.IsFinite(snap.MoveStep) && snap.MoveStep > 0)
        {
            var anchor =
                original[handle].Position
                + (
                    gesture == Gesture.Tangent
                        ? (leftHandle ? original[handle].LeftTangent : original[handle].RightTangent)
                        : Vector2.Zero
                );
            var world = World(anchor + delta);
            world =
                new Vector2(MathF.Round(world.X / snap.MoveStep), MathF.Round(world.Y / snap.MoveStep)) * snap.MoveStep;
            delta = Vector2.Transform(world, worldToLocal) - anchor;
        }
        if (gesture == Gesture.Points)
        {
            foreach (int index in selected)
                next[index] = original[index] with { Position = original[index].Position + delta };
        }
        else
        {
            var point = original[handle];
            var tangent = (leftHandle ? point.LeftTangent : point.RightTangent) + delta;
            var opposite = leftHandle ? point.RightTangent : point.LeftTangent;
            if (point.Mode == ShapeTangentMode.Continuous && tangent.LengthSquared() > 0)
                opposite = -Vector2.Normalize(tangent) * opposite.Length();
            next[handle] = point with
            {
                LeftTangent = leftHandle ? tangent : opposite,
                RightTangent = leftHandle ? opposite : tangent,
            };
        }
        Write(next);
    }

    private bool Nearest(Vector2 local, out int segment, out float t, out Vector2 at)
    {
        at = default;
        if (!ShapeOutline.FindNearest(points, open, detail, local, out segment, out t, out _))
            return false;
        at = ShapeOutline.Evaluate(points, open, segment, t);
        return Vector2.Distance(Screen(at), pointer.Position) <= 8;
    }

    private Vector2 Screen(Vector2 local)
    {
        var clip = Vector4.Transform(new Vector4(World(local), 0, 1), pointer.ViewProjection);
        if (clip.W <= 0)
            return new Vector2(float.PositiveInfinity);
        return new Vector2(
            (clip.X / clip.W + 1) * pointer.ViewSize.X * 0.5f,
            (1 - clip.Y / clip.W) * pointer.ViewSize.Y * 0.5f
        );
    }

    private bool TryLocal(in ToolPointerEvent e, out Vector2 local)
    {
        local = default;
        if (MathF.Abs(e.Ray.Direction.Z) < 0.000001f)
            return false;
        var world = e.Ray.Origin - e.Ray.Direction * (e.Ray.Origin.Z / e.Ray.Direction.Z);
        local = Vector2.Transform(new Vector2(world.X, world.Y), worldToLocal);
        return float.IsFinite(local.X) && float.IsFinite(local.Y);
    }
}
