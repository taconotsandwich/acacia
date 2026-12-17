using System.Numerics;
using Acacia.Editor.Authoring;
using Acacia.Editor.Inspection;
using Acacia.Editor.Undo;
using Acacia.Editor.World;
using Acacia.Engine;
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
    private ShapePoint[] _points = Array.Empty<ShapePoint>();
    private Vector2[] _outline = Array.Empty<Vector2>();
    private bool _open;
    private int _detail = 16;
    private Matrix3x2 _localToWorld = Matrix3x2.Identity;
    private Matrix3x2 _worldToLocal = Matrix3x2.Identity;
    private bool _invertible;
    private OperationScope? _operation;
    private ShapePoint[]? _before;
    private ShapePoint[]? _dragPoints;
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
        _points = ShapePointValues.Read(target);
        _open = ShapePointValues.Get(target, "IsOpenEnded").BoolValue;
        _detail = checked((int)ShapePointValues.Get(target, "SplineDetail").IntValue);
        var transform = EditorApi.Invoke<NodePose2D>(
            EditorRoutes.WORLD_WORLD_NODES_GET_TRANSFORM2_D,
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
        ShapeOutline.Compute(_points, _open, _detail, result);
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
        EditorApi.Invoke(EditorRoutes.TERRAIN2D_SHAPE_TOOL_SELECTION_CHANGED);
    }

    internal bool CanEditPoint => _gesture == Gesture.None;

    internal bool TryGetSelectedPoint(out NodeRef target, out int index, out ShapePoint point)
    {
        target = default;
        index = -1;
        point = default;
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
        return true;
    }

    public void SetSelectedPoint(int index, ShapePoint point)
    {
        if (Active != this || _node is null || !_selected.Contains(index) || index >= _points.Length)
            throw new InvalidOperationException("The point must belong to the active tool's selection.");
        if (_gesture != Gesture.None)
            throw new InvalidOperationException("Finish the current shape gesture before editing a point.");
        _ = point.ToNative();
        using var scope = EditorUndo.BeginOperationScope("Edit terrain point");
        var next = _points.ToArray();
        next[index] = point;
        Write(next);
    }

    private void Write(ShapePoint[] next)
    {
        if (_node is not { } target || _points.SequenceEqual(next))
            return;
        ShapePointValues.Write(target, next);
        _points = next;
        RebuildOutline();
    }

    private void BeginGesture(Gesture kind)
    {
        _before = _points.ToArray();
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
}
