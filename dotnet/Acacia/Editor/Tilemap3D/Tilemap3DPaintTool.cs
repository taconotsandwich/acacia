using System.Numerics;
using Acacia.Editor.Assets;
using Acacia.Editor.Authoring;
using Acacia.Editor.Inspection;
using Acacia.Editor.Undo;
using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Tilemap3D;

namespace Acacia.Editor;

[EditorTool(
    "acacia.tilemap3d.paint",
    Name = "Paint Tiles",
    ComponentTarget = typeof(Acacia.Engine.Tilemap3D.Tilemap3D),
    Icon = "builtin:tilemap-paint",
    Dimensions = EditorTargetDimensions.D3
)]
public sealed partial class Tilemap3DPaintTool : EditorTool
{
    internal static Tilemap3DPaintTool? Active { get; private set; }
    internal static event Action? ContentChanged;
    internal Tilemap3DTile[] Tiles { get; private set; } = [];
    private Tilemap3DBrush Brush => Tilemap3DBrush.Current;
    private NodeRef? node;
    private AssetId dataId;
    private TileData3D? data;
    private Vector3 cellSize;
    private Vector3 anchor;
    private Matrix4x4 localToWorld;
    private Matrix4x4 worldToLocal;
    private bool invertible;
    private bool stroking;
    private bool committing;
    private Tilemap3DPaintMode strokeMode;
    private int strokeTile;
    private CellOrientation strokeOrientation;
    private readonly HashSet<Vector3Int> stroke = new();
    private Vector3Int? cursor;
    private Ray? lastRay;
    private readonly HashSet<Vector3Int> committedPreview = new();
    private int previewTile;
    private CellOrientation previewOrientation;
    private Tilemap3DPaintMode previewMode;

    public override bool IsAvailable() =>
        Selection.Nodes.Count == 1
        && Selection.Active is { } target
        && Inspector
            .GetComponentSchemas(target)
            .Any(schema => schema.ComponentType.StableId == Tilemap3DValues.Component.StableId)
        && !Tilemap3DValues.Get(target, "Tileset").AssetValue.IsEmpty;

    protected override void OnActivated()
    {
        node = Selection.Active;
        Reload();
        Active = this;
        EditorEvents.SelectionChanged += SelectionChanged;
        EditorEvents.UndoChanged += Reload;
        EditorEvents.HierarchyChanged += Reload;
        EditorEvents.WorldChanged += WorldChanged;
        EditorEvents.AssetsChanged += AssetsChanged;
        Brush.Changed += BrushChanged;
        ContentChanged?.Invoke();
    }

    protected override void OnWillBeDeactivated()
    {
        Cancel();
        EditorEvents.SelectionChanged -= SelectionChanged;
        EditorEvents.UndoChanged -= Reload;
        EditorEvents.HierarchyChanged -= Reload;
        EditorEvents.WorldChanged -= WorldChanged;
        EditorEvents.AssetsChanged -= AssetsChanged;
        Brush.Changed -= BrushChanged;
        Active = null;
        lastRay = null;
        committedPreview.Clear();
        committedBoxPreview = null;
        ReleaseData();
        node = null;
        ContentChanged?.Invoke();
    }

    protected override void OnDisable() => ReleaseData();

    private void ReleaseData()
    {
        data?.Dispose();
        data = null;
        Tiles = [];
    }

    private void SelectionChanged(SelectionChangedEvent _)
    {
        Cancel();
        node = Selection.Active;
        Reload();
    }

    private void WorldChanged(string _)
    {
        Cancel();
        node = Selection.Active;
        Reload();
    }

    private void AssetsChanged(AssetChanges _) => Reload();

    private void BrushChanged()
    {
        Cancel();
        Retarget();
    }

    private void Retarget() =>
        cursor = lastRay is { } ray && data is not null && invertible ? Target(ray, Brush.Mode) : null;

    private void Reload()
    {
        if (committing)
            return;
        committedPreview.Clear();
        committedBoxPreview = null;
        Cancel();
        ReleaseData();
        if (node is not { } target || !IsAvailable())
            return;
        dataId = Tilemap3DValues.Get(target, "TileData").AssetValue;
        data = dataId.IsEmpty ? new TileData3D() : Tilemap3DValues.DecodeSource(EditorAssets.ReadBytes(dataId));
        Tiles = Tilemap3DValues.Tiles(Tilemap3DValues.Get(target, "Tileset").AssetValue);
        cellSize = Tilemap3DValues.Vector(target, "CellSize");
        anchor = Tilemap3DValues.Vector(target, "TileAnchor");
        localToWorld = Tilemap3DValues.WorldMatrix(target);
        invertible = Matrix4x4.Invert(localToWorld, out worldToLocal);
        Retarget();
        ContentChanged?.Invoke();
    }

    protected override ToolResponse OnPointer(in ToolPointerEvent e)
    {
        if (data is null || !invertible)
            return ToolResponse.Ignored;
        lastRay = e.Ray;
        var mode = stroking ? strokeMode : EffectiveMode(e.Button);
        cursor = Target(e.Ray, mode);
        if (e.Phase == ToolPointerPhase.Move)
            return ToolResponse.Handled;
        if (e.Phase == ToolPointerPhase.Down)
        {
            if (e.Button is not (ToolPointerButton.Primary or ToolPointerButton.Secondary) || cursor is null)
                return ToolResponse.Ignored;
            if (mode == Tilemap3DPaintMode.Pick)
            {
                var value = data.GetTile(cursor.Value);
                Brush.TileId = value.TileId;
                Brush.Orientation = value.Orientation;
                return ToolResponse.Handled;
            }
            if (!IsErase(mode) && !Tiles.Any(tile => tile.Id == Brush.TileId))
                return ToolResponse.Handled;
            Cancel();
            stroking = true;
            strokeMode = mode;
            strokeTile = IsErase(mode) ? -1 : Brush.TileId;
            strokeOrientation = Brush.Orientation;
            if (IsBox(mode))
                BeginBox(cursor.Value);
            else
                stroke.Add(cursor.Value);
            return ToolResponse.Captured;
        }
        if (!stroking)
            return ToolResponse.Handled;
        if (IsBox(strokeMode))
            UpdateBox(e);
        else if (cursor is { } cell)
            stroke.Add(cell);
        if (e.Phase == ToolPointerPhase.Up)
            Commit();
        return ToolResponse.Handled;
    }

    private Tilemap3DPaintMode EffectiveMode(ToolPointerButton button) =>
        button == ToolPointerButton.Secondary && Brush.Mode == Tilemap3DPaintMode.Paint
            ? Tilemap3DPaintMode.Erase
            : Brush.Mode;

    private Vector3Int? Target(Ray ray, Tilemap3DPaintMode mode)
    {
        var origin = Vector3.Transform(ray.Origin, worldToLocal);
        var direction = Vector3.TransformNormal(ray.Direction, worldToLocal);
        if (data!.Raycast(origin, direction, cellSize, float.PositiveInfinity, out var hit))
        {
            bool adjacent = mode is Tilemap3DPaintMode.Paint or Tilemap3DPaintMode.BoxFill;
            long x = (long)hit.Cell.X + (adjacent ? hit.Normal.X : 0);
            long y = (long)hit.Cell.Y + (adjacent ? hit.Normal.Y : 0);
            long z = (long)hit.Cell.Z + (adjacent ? hit.Normal.Z : 0);
            if (
                x < int.MinValue
                || x >= int.MaxValue
                || y < int.MinValue
                || y >= int.MaxValue
                || z < int.MinValue
                || z >= int.MaxValue
            )
                return null;
            return new((int)x, (int)y, (int)z);
        }
        if (mode is Tilemap3DPaintMode.Erase or Tilemap3DPaintMode.Pick)
            return null;
        return Floor(origin, direction);
    }

    private Vector3Int? Floor(Vector3 origin, Vector3 direction, int? plane = null)
    {
        int axis = FloorDimension;
        int level = plane ?? Brush.FloorLevel;
        float velocity = Component(direction, axis);
        if (MathF.Abs(velocity) < 0.000001f)
            return null;
        float distance = (level * Component(cellSize, axis) - Component(origin, axis)) / velocity;
        if (!float.IsFinite(distance) || distance < 0)
            return null;
        Vector3 position = (origin + distance * direction) / cellSize;
        if (
            !float.IsFinite(position.X)
            || !float.IsFinite(position.Y)
            || !float.IsFinite(position.Z)
            || position.X <= int.MinValue
            || position.Y <= int.MinValue
            || position.Z <= int.MinValue
            || position.X >= int.MaxValue - 1f
            || position.Y >= int.MaxValue - 1f
            || position.Z >= int.MaxValue - 1f
        )
            return null;
        var cell = new Vector3Int(
            (int)MathF.Floor(position.X),
            (int)MathF.Floor(position.Y),
            (int)MathF.Floor(position.Z)
        );
        return axis switch
        {
            0 => new(level, cell.Y, cell.Z),
            1 => new(cell.X, level, cell.Z),
            _ => new(cell.X, cell.Y, level),
        };
    }

    private int FloorDimension =>
        Brush.FloorAxis switch
        {
            CellAxis.PositiveX or CellAxis.NegativeX => 0,
            CellAxis.PositiveY or CellAxis.NegativeY => 1,
            _ => 2,
        };

    private static float Component(Vector3 vector, int axis) =>
        axis == 0 ? vector.X
        : axis == 1 ? vector.Y
        : vector.Z;

    private static Vector3 Vector(Vector3Int cell) => new(cell.X, cell.Y, cell.Z);

    private void Commit()
    {
        if (!stroking || (stroke.Count == 0 && box is null) || data is null || node is not { } target)
        {
            Cancel();
            return;
        }
        committing = true;
        try
        {
            using var next = TileData3D.FromBytes(data.ToBytes());
            if (box is { } bounds)
                next.BoxFill(bounds, strokeTile, strokeOrientation);
            else
                foreach (var cell in stroke)
                    next.SetTile(cell, strokeTile, strokeOrientation);
            byte[] bytes = next.ToBytes();
            if (bytes.AsSpan().SequenceEqual(data.ToBytes()))
                return;
            string path = dataId.IsEmpty
                ? Tilemap3DValues.NewDataPath(WorldNodes.GetNode(target).Name)
                : EditorAssets.GetPath(dataId);
            using var scope = EditorUndo.BeginOperationScope("Paint tiles");
            var written = EditorAssets.WriteBytes(path, Tilemap3DValues.EncodeSource(next), "Paint tiles");
            if (dataId.IsEmpty)
                Tilemap3DValues.Set(target, "TileData", PropertyValue.Asset(written));
            dataId = written;
            data.Dispose();
            data = TileData3D.FromBytes(bytes);
            committedPreview.Clear();
            committedPreview.UnionWith(stroke);
            committedBoxPreview = box;
            previewTile = strokeTile;
            previewOrientation = strokeOrientation;
            previewMode = strokeMode;
        }
        finally
        {
            committing = false;
            Cancel();
        }
    }

    private void Cancel()
    {
        stroking = false;
        stroke.Clear();
        box = null;
    }

    protected override ToolResponse OnKey(in ToolKeyEvent e)
    {
        if (!e.Pressed || Active != this)
            return ToolResponse.Ignored;
        int turn = e.Modifiers.HasFlag(ToolModifiers.Shift) ? -1 : 1;
        switch (e.Key)
        {
            case Acacia.Engine.Key.KeyA:
                Brush.Orientation = Brush.Orientation.RotateX(turn);
                break;
            case Acacia.Engine.Key.KeyS:
                Brush.Orientation = Brush.Orientation.RotateY(turn);
                break;
            case Acacia.Engine.Key.KeyD:
                Brush.Orientation = Brush.Orientation.RotateZ(turn);
                break;
            case Acacia.Engine.Key.KeyW:
                Brush.Orientation = CellOrientation.Identity;
                break;
            case Acacia.Engine.Key.KeyQ:
                if (Brush.FloorLevel > int.MinValue)
                    Brush.FloorLevel--;
                break;
            case Acacia.Engine.Key.KeyE:
                if (Brush.FloorLevel < int.MaxValue - 1)
                    Brush.FloorLevel++;
                break;
            case Acacia.Engine.Key.KeyZ:
                Brush.FloorAxis = CellAxis.PositiveX;
                break;
            case Acacia.Engine.Key.KeyX:
                Brush.FloorAxis = CellAxis.PositiveY;
                break;
            case Acacia.Engine.Key.KeyC:
                Brush.FloorAxis = CellAxis.PositiveZ;
                break;
            case Acacia.Engine.Key.Digit1:
                Brush.Mode = Tilemap3DPaintMode.Paint;
                break;
            case Acacia.Engine.Key.Digit2:
                Brush.Mode = Tilemap3DPaintMode.Erase;
                break;
            case Acacia.Engine.Key.Digit3:
                Brush.Mode = Tilemap3DPaintMode.Pick;
                break;
            case Acacia.Engine.Key.Digit4:
                Brush.Mode = Tilemap3DPaintMode.BoxFill;
                break;
            case Acacia.Engine.Key.Digit5:
                Brush.Mode = Tilemap3DPaintMode.BoxErase;
                break;
            case Acacia.Engine.Key.Escape:
                Cancel();
                break;
            default:
                return ToolResponse.Ignored;
        }
        return ToolResponse.Handled;
    }
}
