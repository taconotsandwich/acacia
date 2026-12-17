using System.Numerics;
using Acacia.Editor.Authoring;
using Acacia.Editor.Viewports;
using Acacia.Engine.Terrain2D;

namespace Acacia.Editor.Terrain2D;

internal sealed partial class Terrain2DShapeTool
{
    protected override ToolResponse OnPointer(in ToolPointerEvent e)
    {
        if (e.Phase != ToolPointerPhase.Move && e.Button != ToolPointerButton.Primary)
            return ToolResponse.Ignored;
        _pointer = e;
        if (_node is null || !_invertible || !TryLocal(e, out var local))
            return ToolResponse.Ignored;
        if (e.Phase == ToolPointerPhase.Move)
        {
            _preview = Nearest(local, out _, out _, out var at) ? at : null;
            return ToolResponse.Handled;
        }
        if (e.Phase == ToolPointerPhase.Down)
            return BeginPointer(e, local);
        if (_gesture == Gesture.None)
            return ToolResponse.Handled;
        if (e.Phase == ToolPointerPhase.Drag || e.Phase == ToolPointerPhase.Up)
            Drag(e, local);
        if (e.Phase == ToolPointerPhase.Up)
            EndGesture();
        return ToolResponse.Handled;
    }

    private ToolResponse BeginPointer(in ToolPointerEvent e, Vector2 local)
    {
        _preview = null;
        _down = local;
        for (int index = 0; index < _points.Length; index++)
        {
            if (Vector2.Distance(Screen(_points[index].Position), e.Position) > 8)
                continue;
            if (e.Modifiers.HasFlag(ToolModifiers.Shift))
            {
                Select(
                    _selected.Contains(index)
                        ? _selected.Where(item => item != index).ToArray()
                        : _selected.Append(index)
                );
                if (!_selected.Contains(index))
                    return ToolResponse.Handled;
            }
            else if (!_selected.Contains(index))
                Select(new[] { index });
            _handle = index;
            BeginGesture(Gesture.Points);
            return ToolResponse.Captured;
        }
        foreach (int index in _selected)
        {
            var point = _points[index];
            if (point.Mode == ShapeTangentMode.Linear)
                continue;
            foreach (bool left in new[] { true, false })
            {
                var tangent = left ? point.LeftTangent : point.RightTangent;
                if (Vector2.Distance(Screen(point.Position + tangent), e.Position) > 6)
                    continue;
                _handle = index;
                _leftHandle = left;
                BeginGesture(Gesture.Tangent);
                return ToolResponse.Captured;
            }
        }
        if (Nearest(local, out int segment, out float t, out _))
        {
            BeginGesture(Gesture.Points);
            int end = (segment + 1) % _points.Length;
            ShapeOutline.Split(_points[segment], _points[end], t, out var start, out var inserted, out var finish);
            var next = _points.ToList();
            next[segment] = start;
            next[end] = finish;
            next.Insert(segment + 1, inserted);
            _handle = segment + 1;
            Write(next.ToArray());
            Select(new[] { _handle });
            _dragPoints = _points.ToArray();
            return ToolResponse.Captured;
        }
        _boxStart = _boxEnd = e.Position;
        _boxSelection = e.Modifiers.HasFlag(ToolModifiers.Shift) ? _selected.ToArray() : Array.Empty<int>();
        Select(_boxSelection);
        _gesture = Gesture.Box;
        return ToolResponse.Captured;
    }

    private void Drag(in ToolPointerEvent e, Vector2 local)
    {
        if (_gesture == Gesture.Box)
        {
            _boxEnd = e.Position;
            var min = Vector2.Min(_boxStart, _boxEnd);
            var max = Vector2.Max(_boxStart, _boxEnd);
            Select(
                _boxSelection.Concat(
                    Enumerable
                        .Range(0, _points.Length)
                        .Where(index =>
                        {
                            var screen = Screen(_points[index].Position);
                            return screen.X >= min.X && screen.X <= max.X && screen.Y >= min.Y && screen.Y <= max.Y;
                        })
                )
            );
            return;
        }
        var original = _dragPoints!;
        var next = original.ToArray();
        var delta = local - _down;
        if (delta.LengthSquared() == 0)
        {
            Write(next);
            return;
        }
        var snap = new Viewport(new ViewportId("world")).SnapSettings;
        if (snap.Enabled && float.IsFinite(snap.MoveStep) && snap.MoveStep > 0)
        {
            var anchor =
                original[_handle].Position
                + (
                    _gesture == Gesture.Tangent
                        ? (_leftHandle ? original[_handle].LeftTangent : original[_handle].RightTangent)
                        : Vector2.Zero
                );
            var world = World(anchor + delta);
            world =
                new Vector2(MathF.Round(world.X / snap.MoveStep), MathF.Round(world.Y / snap.MoveStep)) * snap.MoveStep;
            delta = Vector2.Transform(world, _worldToLocal) - anchor;
        }
        if (_gesture == Gesture.Points)
        {
            foreach (int index in _selected)
                next[index] = original[index] with { Position = original[index].Position + delta };
        }
        else
        {
            var point = original[_handle];
            var tangent = (_leftHandle ? point.LeftTangent : point.RightTangent) + delta;
            var opposite = _leftHandle ? point.RightTangent : point.LeftTangent;
            if (point.Mode == ShapeTangentMode.Continuous && tangent.LengthSquared() > 0)
                opposite = -Vector2.Normalize(tangent) * opposite.Length();
            next[_handle] = point with
            {
                LeftTangent = _leftHandle ? tangent : opposite,
                RightTangent = _leftHandle ? opposite : tangent,
            };
        }
        Write(next);
    }

    private bool Nearest(Vector2 local, out int segment, out float t, out Vector2 at)
    {
        at = default;
        if (!ShapeOutline.FindNearest(_points, _open, _detail, local, out segment, out t, out _))
            return false;
        at = ShapeOutline.Evaluate(_points, _open, segment, t);
        return Vector2.Distance(Screen(at), _pointer.Position) <= 8;
    }

    private Vector2 Screen(Vector2 local)
    {
        var clip = Vector4.Transform(new Vector4(World(local), 0, 1), _pointer.ViewProjection);
        if (clip.W <= 0)
            return new Vector2(float.PositiveInfinity);
        return new Vector2(
            (clip.X / clip.W + 1) * _pointer.ViewSize.X * 0.5f,
            (1 - clip.Y / clip.W) * _pointer.ViewSize.Y * 0.5f
        );
    }

    private bool TryLocal(in ToolPointerEvent e, out Vector2 local)
    {
        local = default;
        if (MathF.Abs(e.Ray.Direction.Z) < 0.000001f)
            return false;
        var world = e.Ray.Origin - e.Ray.Direction * (e.Ray.Origin.Z / e.Ray.Direction.Z);
        local = Vector2.Transform(new Vector2(world.X, world.Y), _worldToLocal);
        return float.IsFinite(local.X) && float.IsFinite(local.Y);
    }
}
