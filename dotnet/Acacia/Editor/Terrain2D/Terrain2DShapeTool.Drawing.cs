using System.Numerics;
using Acacia.Editor.Authoring;
using Acacia.Editor.Undo;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Terrain2D;

namespace Acacia.Editor.Terrain2D;

internal sealed partial class Terrain2DShapeTool
{
    protected override ToolResponse OnKey(in ToolKeyEvent e)
    {
        if (!e.Pressed || _node is null)
            return ToolResponse.Ignored;
        if (e.Key == Acacia.Engine.Key.Escape)
        {
            if (_before is { } restore)
                Write(restore);
            EndGesture();
            Select(_selected.Where(index => index < _points.Length).ToArray());
            return ToolResponse.Handled;
        }
        if (_gesture != Gesture.None)
            return ToolResponse.Ignored;
        if (e.Key is Acacia.Engine.Key.Delete or Acacia.Engine.Key.Backspace)
        {
            if (_selected.Count > 0 && _points.Length - _selected.Count >= (_open ? 2 : 3))
            {
                using var scope = EditorUndo.BeginOperationScope("Delete terrain points");
                Write(_points.Where((_, index) => !_selected.Contains(index)).ToArray());
                Select(Array.Empty<int>());
            }
            return ToolResponse.Handled;
        }
        var mode = e.Key switch
        {
            Acacia.Engine.Key.Digit1 => ShapeTangentMode.Linear,
            Acacia.Engine.Key.Digit2 => ShapeTangentMode.Continuous,
            Acacia.Engine.Key.Digit3 => ShapeTangentMode.Broken,
            _ => (ShapeTangentMode?)null,
        };
        if (mode is null)
            return ToolResponse.Ignored;
        using (var scope = EditorUndo.BeginOperationScope("Change terrain tangent mode"))
        {
            var next = _points.ToArray();
            foreach (int index in _selected)
                next[index] = PointWithMode(index, mode.Value);
            Write(next);
        }
        return ToolResponse.Handled;
    }

    internal ShapePoint PointWithMode(int index, ShapeTangentMode mode)
    {
        var point = _points[index];
        if (point.Mode == ShapeTangentMode.Linear && mode != ShapeTangentMode.Linear)
        {
            var previous = _points[
                _open ? Math.Max(index - 1, 0) : (index + _points.Length - 1) % _points.Length
            ].Position;
            var following = _points[
                _open ? Math.Min(index + 1, _points.Length - 1) : (index + 1) % _points.Length
            ].Position;
            var direction = following - previous;
            if (direction.LengthSquared() > 0)
                direction = Vector2.Normalize(direction);
            point = point with
            {
                LeftTangent = -direction * Vector2.Distance(point.Position, previous) / 3,
                RightTangent = direction * Vector2.Distance(point.Position, following) / 3,
            };
        }
        else if (mode == ShapeTangentMode.Continuous && point.RightTangent.LengthSquared() > 0)
            point = point with { LeftTangent = -Vector2.Normalize(point.RightTangent) * point.LeftTangent.Length() };
        return point with { Mode = mode };
    }

    protected override void OnDraw(ToolDrawContext draw)
    {
        if (_node is null)
            return;
        // The editor theme's accent, and its dim text color for points that
        // are not selected.
        var accent = new Color(0x6e / 255f, 0x94 / 255f, 0xcc / 255f, 1f);
        var neutral = new Color(0xa8 / 255f, 0xa5 / 255f, 0xb2 / 255f, 1f);
        for (int index = 1; index < _outline.Length; index++)
            draw.Line(World3(_outline[index - 1]), World3(_outline[index]), accent);
        if (!_open && _outline.Length > 2)
            draw.Line(World3(_outline[^1]), World3(_outline[0]), accent);
        for (int index = 0; index < _points.Length; index++)
        {
            var point = _points[index];
            draw.ScreenSquare(World3(point.Position), 8, _selected.Contains(index) ? accent : neutral);
            if (!_selected.Contains(index) || point.Mode == ShapeTangentMode.Linear)
                continue;
            foreach (var tangent in new[] { point.LeftTangent, point.RightTangent })
            {
                var at = World3(point.Position + tangent);
                draw.Line(World3(point.Position), at, neutral);
                draw.ScreenDisc(at, 6, accent);
            }
        }
        if (_preview is { } insertion)
            draw.ScreenDisc(World3(insertion), 8, accent);
        if (_gesture == Gesture.Box && Matrix4x4.Invert(_pointer.ViewProjection, out var inverse))
        {
            var a = Unproject(_boxStart, inverse);
            var b = Unproject(new Vector2(_boxEnd.X, _boxStart.Y), inverse);
            var c = Unproject(_boxEnd, inverse);
            var d = Unproject(new Vector2(_boxStart.X, _boxEnd.Y), inverse);
            draw.Line(a, b, accent);
            draw.Line(b, c, accent);
            draw.Line(c, d, accent);
            draw.Line(d, a, accent);
        }
    }

    private Vector3 Unproject(Vector2 screen, Matrix4x4 inverse)
    {
        var clip = new Vector4(screen.X * 2 / _pointer.ViewSize.X - 1, 1 - screen.Y * 2 / _pointer.ViewSize.Y, 0, 1);
        var world = Vector4.Transform(clip, inverse);
        return new Vector3(world.X, world.Y, world.Z) / world.W;
    }
}
