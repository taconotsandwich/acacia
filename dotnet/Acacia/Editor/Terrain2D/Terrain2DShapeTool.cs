using System.Numerics;
using Acacia.Editor.Authoring;
using Acacia.Editor.Inspection;
using Acacia.Editor.Undo;
using Acacia.Editor.Viewports;
using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.Curves;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Terrain2D;

namespace Acacia.Editor.Terrain2D;

[EditorTool(
    "acacia.terrain2d.shape",
    Name = "Edit Shape",
    ComponentTarget = typeof(Acacia.Engine.Terrain2D.Terrain2D),
    Icon = "builtin:shape-edit"
)]
internal sealed partial class Terrain2DShapeTool : EditorTool
{
    public static Terrain2DShapeTool? Active { get; private set; }
    public IReadOnlyList<int> SelectedPoints => Array.AsReadOnly(_selected.ToArray());
    public event Action? SelectionChanged;

    private readonly SortedSet<int> _selected = new();
    private NodeRef? _node;
    private SplinePoint2D[] _points = Array.Empty<SplinePoint2D>();
    private ShapePointStyle[] _styles = Array.Empty<ShapePointStyle>();
    private Spline2D _spline = new();
    private Vector2[] _outline = Array.Empty<Vector2>();
    private bool _closed;
    private int _detail = 16;
    private Matrix3x2 _localToWorld = Matrix3x2.Identity;
    private Matrix3x2 _worldToLocal = Matrix3x2.Identity;
    private bool _invertible;
    private OperationScope? _operation;
    private (SplinePoint2D[] Points, ShapePointStyle[] Styles)? _before;
    private SplinePoint2D[]? _dragPoints;
    private Gesture _gesture;
    private int _handle;
    private bool _leftHandle;
    private Vector2 _down;
    private Vector2 _boxStart;
    private Vector2 _boxEnd;
    private int[] _boxSelection = Array.Empty<int>();
    private ToolPointerEvent _pointer;
    private Vector2? _preview;

    private enum Gesture
    {
        None,
        Points,
        Tangent,
        Box,
    }

    public override bool IsAvailable() =>
        Selection.Nodes.Count == 1
        && Selection.Active is { } target
        && Inspector
            .GetComponentSchemas(target)
            .Any(schema => schema.ComponentType.StableId == ShapePointValues.Component.StableId);

    protected override void OnActivated()
    {
        LoadSelection();
        Active = this;
        EditorEvents.SelectionChanged += OnNodeSelection;
        EditorEvents.UndoChanged += Refresh;
        EditorEvents.HierarchyChanged += Refresh;
        EditorEvents.WorldChanged += OnWorldChanged;
    }

    protected override void OnWillBeDeactivated()
    {
        EndGesture();
        EditorEvents.SelectionChanged -= OnNodeSelection;
        EditorEvents.UndoChanged -= Refresh;
        EditorEvents.HierarchyChanged -= Refresh;
        EditorEvents.WorldChanged -= OnWorldChanged;
        Active = null;
        _node = null;
        Select(Array.Empty<int>());
    }

    private void OnNodeSelection(SelectionChangedEvent _)
    {
        if (Selection.Active != _node || Selection.Nodes.Count != 1)
            LoadSelection();
    }

    private void OnWorldChanged(string _) => LoadSelection();

    private void LoadSelection()
    {
        EndGesture();
        _node = IsAvailable() ? Selection.Active : null;
        Select(Array.Empty<int>());
        Refresh();
    }

    private void Refresh()
    {
        if (_gesture != Gesture.None || _node is not { } target)
            return;
        (_points, _styles) = ShapePointValues.Read(target);
        _closed = ShapePointValues.Get(target, "Closed").BoolValue;
        _spline = new Spline2D { Points = _points, Closed = _closed };
        _detail = checked((int)ShapePointValues.Get(target, "SplineDetail").IntValue);
        var transform = EditorApi.Invoke<NodePose2D>(
            RouteIds.EDITOR_SESSION_WORLD_NODES_GET_TRANSFORM2D,
            EditorApi.Arg("node", target),
            EditorApi.Arg("worldSpace", true)
        );
        _localToWorld =
            Matrix3x2.CreateScale(transform.Scale)
            * Matrix3x2.CreateRotation(transform.Rotation)
            * Matrix3x2.CreateTranslation(transform.Position);
        _invertible = Matrix3x2.Invert(_localToWorld, out _worldToLocal);
        Select(_selected.Where(index => index < _points.Length).ToArray());
        RebuildOutline();
    }

    private void RebuildOutline()
    {
        var result = new List<Vector2>();
        Acacia.Engine.Terrain2D.Terrain2D.ComputeOutline(_spline, _detail, result);
        _outline = result.ToArray();
    }

    private void Select(IEnumerable<int> indices)
    {
        var next = new SortedSet<int>(indices);
        if (_selected.SetEquals(next))
            return;
        _selected.Clear();
        _selected.UnionWith(next);
        SelectionChanged?.Invoke();
        EditorApi.Invoke(RouteIds.EDITOR_SESSION_TERRAIN2D_SHAPE_TOOL_SELECTION_CHANGED);
    }

    internal bool CanEditPoint => _gesture == Gesture.None;

    internal bool TryGetSelectedPoint(
        out NodeRef target,
        out int index,
        out SplinePoint2D point,
        out ShapePointStyle style
    )
    {
        target = default;
        index = -1;
        point = default;
        style = default;
        if (
            Active != this
            || _selected.Count != 1
            || _node is not { } current
            || Selection.Active != current
            || !IsAvailable()
        )
            return false;
        index = _selected.Min;
        if (index < 0 || index >= _points.Length)
            return false;
        target = current;
        point = _points[index];
        style = _styles[index];
        return true;
    }

    public void SetSelectedPoint(int index, SplinePoint2D point, ShapePointStyle style)
    {
        if (Active != this || _node is null || !_selected.Contains(index) || index >= _points.Length)
            throw new InvalidOperationException("The point must belong to the active tool's selection.");
        if (_gesture != Gesture.None)
            throw new InvalidOperationException("Finish the current shape gesture before editing a point.");
        _ = style.ToNative();
        var points = _points.ToArray();
        var styles = _styles.ToArray();
        points[index] = point;
        styles[index] = style;
        using var scope = EditorUndo.BeginOperationScope("Edit terrain point");
        Write(points, styles);
    }

    private void Write(SplinePoint2D[] points) => Write(points, _styles);

    /// <summary>
    /// Saves the points and their styles; the spline refuses invalid points before anything is written.
    /// </summary>
    private void Write(SplinePoint2D[] points, ShapePointStyle[] styles)
    {
        if (_node is not { } target || (_points.SequenceEqual(points) && _styles.SequenceEqual(styles)))
            return;
        var spline = new Spline2D { Points = points, Closed = _closed };
        ShapePointValues.Write(target, points, styles);
        _points = points;
        _styles = styles;
        _spline = spline;
        RebuildOutline();
    }

    /// <summary>The fewest points the terrain draws with: three when closed, two when open.</summary>
    private int MinimumPoints => _closed ? 3 : 2;

    private void BeginGesture(Gesture kind)
    {
        _before = (_points.ToArray(), _styles.ToArray());
        _dragPoints = _points.ToArray();
        _operation = EditorUndo.BeginOperationScope("Move shape points");
        _gesture = kind;
    }

    private void EndGesture()
    {
        var scope = _operation;
        _operation = null;
        _before = null;
        _dragPoints = null;
        _gesture = Gesture.None;
        scope?.Dispose();
    }

    private Vector2 World(Vector2 local) => Vector2.Transform(local, _localToWorld);

    private Vector3 World3(Vector2 local) => new(World(local), 0);

    protected override ToolResponse OnKey(in ToolKeyEvent e)
    {
        if (!e.Pressed || _node is null)
            return ToolResponse.Ignored;
        if (e.Key == Acacia.Engine.Input.Key.Escape)
        {
            if (_before is { } restore)
                Write(restore.Points, restore.Styles);
            EndGesture();
            Select(_selected.Where(index => index < _points.Length).ToArray());
            return ToolResponse.Handled;
        }
        if (_gesture != Gesture.None)
            return ToolResponse.Ignored;
        if (e.Key is Acacia.Engine.Input.Key.Delete or Acacia.Engine.Input.Key.Backspace)
        {
            if (_selected.Count > 0 && _points.Length - _selected.Count >= MinimumPoints)
            {
                using var scope = EditorUndo.BeginOperationScope("Delete terrain points");
                Write(
                    _points.Where((_, index) => !_selected.Contains(index)).ToArray(),
                    _styles.Where((_, index) => !_selected.Contains(index)).ToArray()
                );
                Select(Array.Empty<int>());
            }
            return ToolResponse.Handled;
        }
        var mode = e.Key switch
        {
            Acacia.Engine.Input.Key.Digit1 => SplineTangentMode.Linear,
            Acacia.Engine.Input.Key.Digit2 => SplineTangentMode.Continuous,
            Acacia.Engine.Input.Key.Digit3 => SplineTangentMode.Broken,
            Acacia.Engine.Input.Key.Digit4 => SplineTangentMode.Auto,
            _ => (SplineTangentMode?)null,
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

    /// <summary>
    /// Point <paramref name="index"/> in <paramref name="mode"/>. A point leaving a mode
    /// whose handles the spline derives, Linear or Auto, gets handles along the line
    /// between its neighbours, a third of the way to each.
    /// </summary>
    internal SplinePoint2D PointWithMode(int index, SplineTangentMode mode)
    {
        var point = _points[index];
        if (!HasHandles(point) && mode != SplineTangentMode.Linear)
        {
            var previous = _points[
                _closed ? (index + _points.Length - 1) % _points.Length : Math.Max(index - 1, 0)
            ].Position;
            var following = _points[
                _closed ? (index + 1) % _points.Length : Math.Min(index + 1, _points.Length - 1)
            ].Position;
            var direction = following - previous;
            if (direction.LengthSquared() > 0)
                direction = Vector2.Normalize(direction);
            point = point with
            {
                InTangent = -direction * Vector2.Distance(point.Position, previous) / 3,
                OutTangent = direction * Vector2.Distance(point.Position, following) / 3,
            };
        }
        else if (mode == SplineTangentMode.Continuous && point.OutTangent.LengthSquared() > 0)
            point = point with { InTangent = -Vector2.Normalize(point.OutTangent) * point.InTangent.Length() };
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
        if (_closed && _outline.Length > 2)
            draw.Line(World3(_outline[^1]), World3(_outline[0]), accent);
        for (int index = 0; index < _points.Length; index++)
        {
            var point = _points[index];
            draw.ScreenSquare(World3(point.Position), 8, _selected.Contains(index) ? accent : neutral);
            if (!_selected.Contains(index) || !HasHandles(point))
                continue;
            foreach (var tangent in new[] { point.InTangent, point.OutTangent })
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

    protected override ToolResponse OnPointer(in ToolPointerEvent e)
    {
        if (e.Phase != ToolPointerPhase.Move && e.Button != ToolPointerButton.Primary)
            return ToolResponse.Ignored;
        _pointer = e;
        if (_node is null || !_invertible || !TryLocal(e, out var local))
            return ToolResponse.Ignored;
        if (e.Phase == ToolPointerPhase.Move)
        {
            _preview = Nearest(local, out _, out var at) ? at : null;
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
            if (!HasHandles(point))
                continue;
            foreach (bool left in new[] { true, false })
            {
                var tangent = left ? point.InTangent : point.OutTangent;
                if (Vector2.Distance(Screen(point.Position + tangent), e.Position) > 6)
                    continue;
                _handle = index;
                _leftHandle = left;
                BeginGesture(Gesture.Tangent);
                return ToolResponse.Captured;
            }
        }
        if (
            Nearest(local, out float fraction, out _)
            && _spline.TrySplit(fraction, out var split)
            && Acacia.Engine.Terrain2D.Terrain2D.TrySplitStyle(
                _spline,
                new SplineData<ShapePointStyle>(_styles),
                fraction,
                out int inserted,
                out var style
            )
        )
        {
            BeginGesture(Gesture.Points);
            var styles = _styles.ToList();
            styles.Insert(inserted, style);
            _handle = inserted;
            Write(split.Points.ToArray(), styles.ToArray());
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
                        ? (_leftHandle ? original[_handle].InTangent : original[_handle].OutTangent)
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
            var tangent = (_leftHandle ? point.InTangent : point.OutTangent) + delta;
            var opposite = _leftHandle ? point.OutTangent : point.InTangent;
            if (point.Mode == SplineTangentMode.Continuous && tangent.LengthSquared() > 0)
                opposite = -Vector2.Normalize(tangent) * opposite.Length();
            next[_handle] = point with
            {
                InTangent = _leftHandle ? tangent : opposite,
                OutTangent = _leftHandle ? opposite : tangent,
            };
        }
        Write(next);
    }

    /// <summary>
    /// The place on the drawn shape nearest <paramref name="local"/>, when it lies within
    /// eight pixels of the pointer; a shape below its fewest points draws nothing to hit.
    /// </summary>
    private bool Nearest(Vector2 local, out float fraction, out Vector2 at)
    {
        fraction = 0f;
        at = default;
        if (_points.Length < MinimumPoints || !_spline.TryClosestPoint(local, out var nearest))
            return false;
        fraction = nearest.Fraction;
        at = nearest.Position;
        return Vector2.Distance(Screen(at), _pointer.Position) <= 8;
    }

    /// <summary>Whether the point has handles to drag; the spline derives Linear and Auto handles.</summary>
    private static bool HasHandles(SplinePoint2D point) =>
        point.Mode is not (SplineTangentMode.Linear or SplineTangentMode.Auto);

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
