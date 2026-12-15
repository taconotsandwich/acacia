using System.Numerics;
using Acacia.Editor.Authoring;
using Acacia.Editor.Inspection;
using Acacia.Editor.Undo;
using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.Terrain2D;

namespace Acacia.Editor;

[EditorTool(
    "acacia.terrain2d.shape",
    Name = "Edit Shape",
    ComponentTarget = typeof(Acacia.Engine.Terrain2D.Terrain2D),
    Icon = "builtin:shape-edit"
)]
public sealed partial class Terrain2DShapeTool : EditorTool
{
    public static Terrain2DShapeTool? Active { get; private set; }
    public IReadOnlyList<int> SelectedPoints => Array.AsReadOnly(selected.ToArray());
    public event Action? SelectionChanged;

    private readonly SortedSet<int> selected = new();
    private NodeRef? node;
    private ShapePoint[] points = Array.Empty<ShapePoint>();
    private Vector2[] outline = Array.Empty<Vector2>();
    private bool open;
    private int detail = 16;
    private Matrix3x2 localToWorld = Matrix3x2.Identity;
    private Matrix3x2 worldToLocal = Matrix3x2.Identity;
    private bool invertible;
    private OperationScope? operation;
    private ShapePoint[]? before;
    private ShapePoint[]? dragPoints;
    private Gesture gesture;
    private int handle;
    private bool leftHandle;
    private Vector2 down;
    private Vector2 boxStart;
    private Vector2 boxEnd;
    private int[] boxSelection = Array.Empty<int>();
    private ToolPointerEvent pointer;
    private Vector2? preview;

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
        node = null;
        Select(Array.Empty<int>());
    }

    private void OnNodeSelection(SelectionChangedEvent _)
    {
        if (Selection.Active != node || Selection.Nodes.Count != 1)
            LoadSelection();
    }

    private void OnWorldChanged(string _) => LoadSelection();

    private void LoadSelection()
    {
        EndGesture();
        node = IsAvailable() ? Selection.Active : null;
        Select(Array.Empty<int>());
        Refresh();
    }

    private void Refresh()
    {
        if (gesture != Gesture.None || node is not { } target)
            return;
        points = ShapePointValues.Read(target);
        open = ShapePointValues.Get(target, "IsOpenEnded").BoolValue;
        detail = checked((int)ShapePointValues.Get(target, "SplineDetail").IntValue);
        var transform = EditorApi.Invoke<NodePose2D>(
            EditorRoutes.WORLD_WORLD_NODES_GET_TRANSFORM2_D,
            EditorApi.Arg("node", target),
            EditorApi.Arg("worldSpace", true)
        );
        localToWorld =
            Matrix3x2.CreateScale(transform.Scale)
            * Matrix3x2.CreateRotation(transform.Rotation)
            * Matrix3x2.CreateTranslation(transform.Position);
        invertible = Matrix3x2.Invert(localToWorld, out worldToLocal);
        Select(selected.Where(index => index < points.Length).ToArray());
        RebuildOutline();
    }

    private void RebuildOutline()
    {
        var result = new List<Vector2>();
        ShapeOutline.Compute(points, open, detail, result);
        outline = result.ToArray();
    }

    private void Select(IEnumerable<int> indices)
    {
        var next = new SortedSet<int>(indices);
        if (selected.SetEquals(next))
            return;
        selected.Clear();
        selected.UnionWith(next);
        SelectionChanged?.Invoke();
        EditorApi.Invoke(EditorRoutes.TERRAIN2D_SHAPE_TOOL_SELECTION_CHANGED);
    }

    internal bool CanEditPoint => gesture == Gesture.None;

    internal bool TryGetSelectedPoint(out NodeRef target, out int index, out ShapePoint point)
    {
        target = default;
        index = -1;
        point = default;
        if (
            Active != this
            || selected.Count != 1
            || node is not { } current
            || Selection.Active != current
            || !IsAvailable()
        )
            return false;
        index = selected.Min;
        if (index < 0 || index >= points.Length)
            return false;
        target = current;
        point = points[index];
        return true;
    }

    public void SetSelectedPoint(int index, ShapePoint point)
    {
        if (Active != this || node is null || !selected.Contains(index) || index >= points.Length)
            throw new InvalidOperationException("The point must belong to the active tool's selection.");
        if (gesture != Gesture.None)
            throw new InvalidOperationException("Finish the current shape gesture before editing a point.");
        _ = point.ToNative();
        using var scope = EditorUndo.BeginOperationScope("Edit terrain point");
        var next = points.ToArray();
        next[index] = point;
        Write(next);
    }

    private void Write(ShapePoint[] next)
    {
        if (node is not { } target || points.SequenceEqual(next))
            return;
        ShapePointValues.Write(target, next);
        points = next;
        RebuildOutline();
    }

    private void BeginGesture(Gesture kind)
    {
        before = points.ToArray();
        dragPoints = points.ToArray();
        operation = EditorUndo.BeginOperationScope("Move shape points");
        gesture = kind;
    }

    private void EndGesture()
    {
        var scope = operation;
        operation = null;
        before = null;
        dragPoints = null;
        gesture = Gesture.None;
        scope?.Dispose();
    }

    private Vector2 World(Vector2 local) => Vector2.Transform(local, localToWorld);

    private Vector3 World3(Vector2 local) => new(World(local), 0);
}
