using System.Numerics;
using Acacia.Editor.Authoring;
using Acacia.Editor.Inspection;
using Acacia.Editor.Undo;
using Acacia.Editor.Viewports;
using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.Curves;
using Acacia.Engine.Gizmos;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Terrain2D;
using Acacia.Engine.UI;

namespace Acacia.Editor.Terrain2D;

[EditorTool(
    "acacia.terrain2d.shape",
    DisplayName = "Edit Shape",
    ComponentTarget = typeof(Acacia.Engine.Terrain2D.Terrain2D),
    Icon = "builtin:shape-edit"
)]
internal sealed partial class Terrain2DShapeTool : EditorTool
{
    private const ulong TangentHandleIdBase = 1UL << 32;
    private const string ManagedRouteOwner = "Acacia.Editor.Terrain2D.Terrain2DShapeTool";

    public static Terrain2DShapeTool? Active { get; private set; }
    public IReadOnlyList<int> SelectedPoints => Array.AsReadOnly(_selected.ToArray());
    public event Action? SelectionChanged;

    [OnCodeInitializing]
    private static void RegisterManagedRoutes()
    {
        var routes = EditorApi.NativeHost.Routes;
        routes.Register(RouteIds.EDITOR_SESSION_TERRAIN2D_SHAPE_TOOL_GET_STATE, ManagedRouteOwner, GetStateRoute);
        routes.Register(
            RouteIds.EDITOR_SESSION_TERRAIN2D_SHAPE_TOOL_SET_SELECTED_POINT,
            ManagedRouteOwner,
            SetSelectedPointRoute
        );
    }

    [OnCodeDeinitializing]
    private static void UnregisterManagedRoutes() => EditorApi.NativeHost.Routes.UnregisterOwner(ManagedRouteOwner);

    private static EditorHostResponse GetStateRoute(IReadOnlyDictionary<string, EditorHostWireValue> _)
    {
        var active = Active;
        return EditorHostResponse.Success(
            new { active = active is not null, selectedPoints = active?.SelectedPoints ?? Array.Empty<int>() }
        );
    }

    private static EditorHostResponse SetSelectedPointRoute(IReadOnlyDictionary<string, EditorHostWireValue> arguments)
    {
        var active = Active;
        if (active is null)
            return EditorHostResponse.Failure(EditorHostErrorKind.State, "The terrain shape tool is not active.");
        int index = checked((int)ManagedEditorRouteHost.RequiredArgument(arguments, "index").AsI64());
        var point = NativeEditorHostWire.SplinePoint2DValue(
            ManagedEditorRouteHost.RequiredArgument(arguments, "point")
        );
        var style = NativeEditorHostWire.ShapePointStyleValue(
            ManagedEditorRouteHost.RequiredArgument(arguments, "style")
        );
        active.SetSelectedPoint(index, point, style);
        return EditorHostResponse.Success();
    }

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
    private bool _ignoreHandleDrag;
    private Vector2 _dragStartLocal;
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
        InsertedPoint,
        Box,
    }

    protected override bool IsAvailable() =>
        Selection.Nodes.Count == 1
        && Selection.Active is { } target
        && Inspector.GetComponentSchemas(target).Any(schema => schema.ComponentType == ShapePointValues.Component);

    protected override void OnActivated()
    {
        LoadSelection();
        Active = this;
        EditorEvents.SelectionChanged += OnNodeSelection;
        EditorEvents.UndoChanged += OnUndoChanged;
        EditorEvents.HierarchyChanged += OnHierarchyChanged;
        EditorEvents.WorldChanged += OnWorldChanged;
    }

    protected override void OnWillBeDeactivated()
    {
        EndGesture();
        EditorEvents.SelectionChanged -= OnNodeSelection;
        EditorEvents.UndoChanged -= OnUndoChanged;
        EditorEvents.HierarchyChanged -= OnHierarchyChanged;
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

    private void OnUndoChanged(UndoChangedEvent _) => Refresh();

    private void OnHierarchyChanged(HierarchyChangedEvent _) => Refresh();

    private void OnWorldChanged(WorldChangedEvent _) => LoadSelection();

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
        scope.Complete();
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

    private void BeginInsertedGesture()
    {
        _before = (_points.ToArray(), _styles.ToArray());
        _dragPoints = _points.ToArray();
        _operation = EditorUndo.BeginOperationScope("Insert terrain point");
        _gesture = Gesture.InsertedPoint;
    }

    private void EndGesture()
    {
        var scope = _operation;
        _operation = null;
        _before = null;
        _dragPoints = null;
        _ignoreHandleDrag = false;
        _gesture = Gesture.None;
        scope?.Complete();
    }

    private static ulong VertexHandleId(int index) => (ulong)(index + 1);

    private static ulong TangentHandleId(int index, bool left) =>
        TangentHandleIdBase + ((ulong)index << 1) + (left ? 0UL : 1UL);

    private static bool TryParseVertexHandleId(ulong id, out int index)
    {
        if (id >= 1UL && id < TangentHandleIdBase)
        {
            index = (int)(id - 1UL);
            return true;
        }

        index = -1;
        return false;
    }

    private static bool TryParseTangentHandleId(ulong id, out int index, out bool left)
    {
        if (id >= TangentHandleIdBase)
        {
            ulong offset = id - TangentHandleIdBase;
            index = (int)(offset >> 1);
            left = (offset & 1UL) == 0UL;
            return true;
        }

        index = -1;
        left = false;
        return false;
    }

    private Vector2 World(Vector2 local) => Vector2.Transform(local, _localToWorld);

    private Vector3 World3(Vector2 local) => new(World(local), 0);

    protected override void OnHandle(in ToolHandleEvent e)
    {
        if (TryParseVertexHandleId(e.Id, out int vertexIndex))
        {
            HandleVertexEvent(vertexIndex, in e);
            return;
        }

        if (TryParseTangentHandleId(e.Id, out int pointIndex, out bool left))
            HandleTangentEvent(pointIndex, left, in e);
    }

    private void HandleVertexEvent(int index, in ToolHandleEvent e)
    {
        switch (e.Phase)
        {
            case ToolHandlePhase.Started:
                _preview = null;
                if (
                    _node is null
                    || !_invertible
                    || index < 0
                    || index >= _points.Length
                    || e.Value is not ToolHandleValue.Position2D start
                )
                {
                    _ignoreHandleDrag = true;
                    return;
                }

                _ignoreHandleDrag = false;
                if (e.Modifiers.HasFlag(UIActionModifiers.Shift))
                {
                    Select(
                        _selected.Contains(index)
                            ? _selected.Where(item => item != index).ToArray()
                            : _selected.Append(index)
                    );
                    if (!_selected.Contains(index))
                    {
                        _ignoreHandleDrag = true;
                        return;
                    }
                }
                else if (!_selected.Contains(index))
                    Select(new[] { index });

                _handle = index;
                _dragPoints = _points.ToArray();
                _dragStartLocal = Vector2.Transform(start.Value, _worldToLocal);
                _gesture = Gesture.Points;
                break;

            case ToolHandlePhase.Changed:
                if (
                    _ignoreHandleDrag
                    || _gesture != Gesture.Points
                    || _dragPoints is null
                    || e.Value is not ToolHandleValue.Position2D current
                )
                    return;

                var delta = Vector2.Transform(current.Value, _worldToLocal) - _dragStartLocal;
                var next = _dragPoints.ToArray();
                foreach (int selectedIndex in _selected)
                {
                    if (selectedIndex < next.Length)
                    {
                        next[selectedIndex] = _dragPoints[selectedIndex] with
                        {
                            Position = _dragPoints[selectedIndex].Position + delta,
                        };
                    }
                }

                Write(next);
                break;

            case ToolHandlePhase.Ended:
                _dragPoints = null;
                _ignoreHandleDrag = false;
                _gesture = Gesture.None;
                break;

            case ToolHandlePhase.Cancelled:
                _dragPoints = null;
                _ignoreHandleDrag = false;
                _gesture = Gesture.None;
                Refresh();
                break;
        }
    }

    private void HandleTangentEvent(int index, bool left, in ToolHandleEvent e)
    {
        switch (e.Phase)
        {
            case ToolHandlePhase.Started:
                _preview = null;
                if (
                    _node is null
                    || !_invertible
                    || index < 0
                    || index >= _points.Length
                    || !HasHandles(_points[index])
                    || e.Value is not ToolHandleValue.Position2D start
                )
                {
                    _ignoreHandleDrag = true;
                    return;
                }

                _ignoreHandleDrag = false;
                _handle = index;
                _leftHandle = left;
                _dragPoints = _points.ToArray();
                _dragStartLocal = Vector2.Transform(start.Value, _worldToLocal);
                _gesture = Gesture.Tangent;
                break;

            case ToolHandlePhase.Changed:
                if (
                    _ignoreHandleDrag
                    || _gesture != Gesture.Tangent
                    || _dragPoints is null
                    || _handle >= _dragPoints.Length
                    || e.Value is not ToolHandleValue.Position2D current
                )
                    return;

                var delta = Vector2.Transform(current.Value, _worldToLocal) - _dragStartLocal;
                var next = _dragPoints.ToArray();
                var point = _dragPoints[_handle];
                var tangent = (_leftHandle ? point.InTangent : point.OutTangent) + delta;
                var opposite = _leftHandle ? point.OutTangent : point.InTangent;
                if (point.Mode == SplineTangentMode.Continuous && tangent.LengthSquared() > 0)
                    opposite = -Vector2.Normalize(tangent) * opposite.Length();
                next[_handle] = point with
                {
                    InTangent = _leftHandle ? tangent : opposite,
                    OutTangent = _leftHandle ? opposite : tangent,
                };
                Write(next);
                break;

            case ToolHandlePhase.Ended:
                _dragPoints = null;
                _ignoreHandleDrag = false;
                _gesture = Gesture.None;
                break;

            case ToolHandlePhase.Cancelled:
                _dragPoints = null;
                _ignoreHandleDrag = false;
                _gesture = Gesture.None;
                Refresh();
                break;
        }
    }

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
                scope.Complete();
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
            scope.Complete();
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
        // The editor theme's accent for the spline outline, and its dim text color
        // for unselected vertices and tangent connector lines.
        var accent = new Color(0x6e / 255f, 0x94 / 255f, 0xcc / 255f, 1f);
        var neutral = new Color(0xa8 / 255f, 0xa5 / 255f, 0xb2 / 255f, 1f);
        for (int index = 1; index < _outline.Length; index++)
            draw.Line(World3(_outline[index - 1]), World3(_outline[index]), accent);
        if (_closed && _outline.Length > 2)
            draw.Line(World3(_outline[^1]), World3(_outline[0]), accent);
        for (int index = 0; index < _points.Length; index++)
        {
            var point = _points[index];
            bool selected = _selected.Contains(index);
            draw.Handle(
                ToolHandle.FreeMove2D(
                    VertexHandleId(index),
                    World(point.Position),
                    sizePx: 8f,
                    shape: GizmoMarkerShape.Square,
                    color: selected ? null : neutral,
                    label: "Move shape points"
                )
            );
            if (!selected || !HasHandles(point))
                continue;
            foreach (bool left in new[] { true, false })
            {
                var tangent = left ? point.InTangent : point.OutTangent;
                var worldPos = World(point.Position + tangent);
                draw.Line(World3(point.Position), new Vector3(worldPos, 0), neutral);
                draw.Handle(
                    ToolHandle.FreeMove2D(
                        TangentHandleId(index, left),
                        worldPos,
                        sizePx: 6f,
                        shape: GizmoMarkerShape.Dot,
                        label: "Move shape tangent"
                    )
                );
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
        if (_gesture is not (Gesture.Box or Gesture.InsertedPoint))
            return ToolResponse.Handled;
        if (e.Phase == ToolPointerPhase.Drag || e.Phase == ToolPointerPhase.Up)
            DragPointer(e, local);
        if (e.Phase == ToolPointerPhase.Up)
            EndGesture();
        return ToolResponse.Handled;
    }

    private ToolResponse BeginPointer(in ToolPointerEvent e, Vector2 local)
    {
        _preview = null;
        _down = local;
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
            BeginInsertedGesture();
            var styles = _styles.ToList();
            styles.Insert(inserted, style);
            _handle = inserted;
            Write(split.Points.ToArray(), styles.ToArray());
            Select(new[] { _handle });
            _dragPoints = _points.ToArray();
            return ToolResponse.Captured;
        }
        _boxStart = _boxEnd = e.Position;
        _boxSelection = e.Modifiers.HasFlag(UIActionModifiers.Shift) ? _selected.ToArray() : Array.Empty<int>();
        Select(_boxSelection);
        _gesture = Gesture.Box;
        return ToolResponse.Captured;
    }

    private void DragPointer(in ToolPointerEvent e, Vector2 local)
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
            var anchor = original[_handle].Position;
            var world = World(anchor + delta);
            world =
                new Vector2(MathF.Round(world.X / snap.MoveStep), MathF.Round(world.Y / snap.MoveStep)) * snap.MoveStep;
            delta = Vector2.Transform(world, _worldToLocal) - anchor;
        }
        foreach (int index in _selected)
            next[index] = original[index] with { Position = original[index].Position + delta };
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
