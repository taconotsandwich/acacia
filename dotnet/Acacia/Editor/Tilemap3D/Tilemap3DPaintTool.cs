using System.Numerics;
using Acacia.Editor.Assets;
using Acacia.Editor.Authoring;
using Acacia.Editor.Inspection;
using Acacia.Editor.Undo;
using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;
using Acacia.Engine.Rendering3D;
using Acacia.Engine.Tilemap3D;

namespace Acacia.Editor.Tilemap3D;

[EditorTool(
    "acacia.tilemap3d.paint",
    Name = "Paint Tiles",
    ComponentTarget = typeof(Acacia.Engine.Tilemap3D.Tilemap3D),
    Icon = "builtin:tilemap-paint",
    Dimensions = EditorTargetDimensions.D3
)]
internal sealed partial class Tilemap3DPaintTool : EditorTool
{
    internal static Tilemap3DPaintTool? Active { get; private set; }
    internal static event Action? ContentChanged;
    internal Tilemap3DTile[] Tiles { get; private set; } = [];
    private Tilemap3DBrush Brush => Tilemap3DBrush.Current;
    private NodeRef? _node;
    private AssetId _dataId;
    private TileData3D? _data;
    private Vector3 _cellSize;
    private Vector3 _anchor;
    private Matrix4x4 _localToWorld;
    private Matrix4x4 _worldToLocal;
    private bool _invertible;
    private bool _stroking;
    private bool _committing;
    private Tilemap3DPaintMode _strokeMode;
    private int _strokeTile;
    private CellOrientation _strokeOrientation;
    private readonly HashSet<Vector3Int> _stroke = new();
    private Vector3Int? _cursor;
    private Ray? _lastRay;
    private readonly HashSet<Vector3Int> _committedPreview = new();
    private int _previewTile;
    private CellOrientation _previewOrientation;
    private Tilemap3DPaintMode _previewMode;

    public override bool IsAvailable() =>
        Selection.Nodes.Count == 1
        && Selection.Active is { } target
        && Inspector
            .GetComponentSchemas(target)
            .Any(schema => schema.ComponentType.StableId == Tilemap3DValues.Component.StableId)
        && !Tilemap3DValues.Get(target, "Tileset").AssetValue.IsEmpty;

    protected override void OnActivated()
    {
        _node = Selection.Active;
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
        _lastRay = null;
        _committedPreview.Clear();
        _committedBoxPreview = null;
        ReleaseData();
        _node = null;
        ContentChanged?.Invoke();
    }

    protected override void OnDisable() => ReleaseData();

    private void ReleaseData()
    {
        _data?.Dispose();
        _data = null;
        Tiles = [];
    }

    private void SelectionChanged(SelectionChangedEvent _)
    {
        Cancel();
        _node = Selection.Active;
        Reload();
    }

    private void WorldChanged(string _)
    {
        Cancel();
        _node = Selection.Active;
        Reload();
    }

    private void AssetsChanged(AssetChanges _) => Reload();

    private void BrushChanged()
    {
        Cancel();
        Retarget();
    }

    private void Retarget() =>
        _cursor = _lastRay is { } ray && _data is not null && _invertible ? Target(ray, Brush.Mode) : null;

    private void Reload()
    {
        if (_committing)
            return;
        _committedPreview.Clear();
        _committedBoxPreview = null;
        Cancel();
        ReleaseData();
        if (_node is not { } target || !IsAvailable())
            return;
        _dataId = Tilemap3DValues.Get(target, "TileData").AssetValue;
        _data = _dataId.IsEmpty ? new TileData3D() : Tilemap3DValues.DecodeSource(EditorAssets.ReadBytes(_dataId));
        Tiles = Tilemap3DValues.Tiles(Tilemap3DValues.Get(target, "Tileset").AssetValue);
        _cellSize = Tilemap3DValues.Vector(target, "CellSize");
        _anchor = Tilemap3DValues.Vector(target, "TileAnchor");
        _localToWorld = Tilemap3DValues.WorldMatrix(target);
        _invertible = Matrix4x4.Invert(_localToWorld, out _worldToLocal);
        Retarget();
        ContentChanged?.Invoke();
    }

    protected override ToolResponse OnPointer(in ToolPointerEvent e)
    {
        if (_data is null || !_invertible)
            return ToolResponse.Ignored;
        _lastRay = e.Ray;
        var mode = _stroking ? _strokeMode : EffectiveMode(e.Button);
        _cursor = Target(e.Ray, mode);
        if (e.Phase == ToolPointerPhase.Move)
            return ToolResponse.Handled;
        if (e.Phase == ToolPointerPhase.Down)
        {
            if (e.Button is not (ToolPointerButton.Primary or ToolPointerButton.Secondary) || _cursor is null)
                return ToolResponse.Ignored;
            if (mode == Tilemap3DPaintMode.Pick)
            {
                var value = _data.GetTile(_cursor.Value);
                Brush.TileId = value.TileId;
                Brush.Orientation = value.Orientation;
                return ToolResponse.Handled;
            }
            if (!IsErase(mode) && !Tiles.Any(tile => tile.Id == Brush.TileId))
                return ToolResponse.Handled;
            Cancel();
            _stroking = true;
            _strokeMode = mode;
            _strokeTile = IsErase(mode) ? -1 : Brush.TileId;
            _strokeOrientation = Brush.Orientation;
            if (IsBox(mode))
                BeginBox(_cursor.Value);
            else
                _stroke.Add(_cursor.Value);
            return ToolResponse.Captured;
        }
        if (!_stroking)
            return ToolResponse.Handled;
        if (IsBox(_strokeMode))
            UpdateBox(e);
        else if (_cursor is { } cell)
            _stroke.Add(cell);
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
        var origin = Vector3.Transform(ray.Origin, _worldToLocal);
        var direction = Vector3.TransformNormal(ray.Direction, _worldToLocal);
        if (_data!.Raycast(origin, direction, _cellSize, float.PositiveInfinity, out var hit))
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
        float distance = (level * Component(_cellSize, axis) - Component(origin, axis)) / velocity;
        if (!float.IsFinite(distance) || distance < 0)
            return null;
        Vector3 position = (origin + distance * direction) / _cellSize;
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
        if (!_stroking || (_stroke.Count == 0 && _box is null) || _data is null || _node is not { } target)
        {
            Cancel();
            return;
        }
        _committing = true;
        try
        {
            using var next = TileData3D.FromBytes(_data.ToBytes());
            if (_box is { } bounds)
                next.BoxFill(bounds, _strokeTile, _strokeOrientation);
            else
                foreach (var cell in _stroke)
                    next.SetTile(cell, _strokeTile, _strokeOrientation);
            byte[] bytes = next.ToBytes();
            if (bytes.AsSpan().SequenceEqual(_data.ToBytes()))
                return;
            string path = _dataId.IsEmpty
                ? Tilemap3DValues.NewDataPath(WorldNodes.GetNode(target).Name)
                : EditorAssets.GetPath(_dataId);
            using var scope = EditorUndo.BeginOperationScope("Paint tiles");
            var written = EditorAssets.WriteBytes(path, Tilemap3DValues.EncodeSource(next), "Paint tiles");
            if (_dataId.IsEmpty)
                Tilemap3DValues.Set(target, "TileData", PropertyValue.Asset(written));
            _dataId = written;
            _data.Dispose();
            _data = TileData3D.FromBytes(bytes);
            _committedPreview.Clear();
            _committedPreview.UnionWith(_stroke);
            _committedBoxPreview = _box;
            _previewTile = _strokeTile;
            _previewOrientation = _strokeOrientation;
            _previewMode = _strokeMode;
        }
        finally
        {
            _committing = false;
            Cancel();
        }
    }

    private void Cancel()
    {
        _stroking = false;
        _stroke.Clear();
        _box = null;
    }

    protected override ToolResponse OnKey(in ToolKeyEvent e)
    {
        if (!e.Pressed || Active != this)
            return ToolResponse.Ignored;
        int turn = e.Modifiers.HasFlag(ToolModifiers.Shift) ? -1 : 1;
        switch (e.Key)
        {
            case Acacia.Engine.Input.Key.KeyA:
                Brush.Orientation = Brush.Orientation.RotateX(turn);
                break;
            case Acacia.Engine.Input.Key.KeyS:
                Brush.Orientation = Brush.Orientation.RotateY(turn);
                break;
            case Acacia.Engine.Input.Key.KeyD:
                Brush.Orientation = Brush.Orientation.RotateZ(turn);
                break;
            case Acacia.Engine.Input.Key.KeyW:
                Brush.Orientation = CellOrientation.Identity;
                break;
            case Acacia.Engine.Input.Key.KeyQ:
                if (Brush.FloorLevel > int.MinValue)
                    Brush.FloorLevel--;
                break;
            case Acacia.Engine.Input.Key.KeyE:
                if (Brush.FloorLevel < int.MaxValue - 1)
                    Brush.FloorLevel++;
                break;
            case Acacia.Engine.Input.Key.KeyZ:
                Brush.FloorAxis = CellAxis.PositiveX;
                break;
            case Acacia.Engine.Input.Key.KeyX:
                Brush.FloorAxis = CellAxis.PositiveY;
                break;
            case Acacia.Engine.Input.Key.KeyC:
                Brush.FloorAxis = CellAxis.PositiveZ;
                break;
            case Acacia.Engine.Input.Key.Digit1:
                Brush.Mode = Tilemap3DPaintMode.Paint;
                break;
            case Acacia.Engine.Input.Key.Digit2:
                Brush.Mode = Tilemap3DPaintMode.Erase;
                break;
            case Acacia.Engine.Input.Key.Digit3:
                Brush.Mode = Tilemap3DPaintMode.Pick;
                break;
            case Acacia.Engine.Input.Key.Digit4:
                Brush.Mode = Tilemap3DPaintMode.BoxFill;
                break;
            case Acacia.Engine.Input.Key.Digit5:
                Brush.Mode = Tilemap3DPaintMode.BoxErase;
                break;
            case Acacia.Engine.Input.Key.Escape:
                Cancel();
                break;
            default:
                return ToolResponse.Ignored;
        }
        return ToolResponse.Handled;
    }

    private BoundsInt? _box;
    private BoundsInt? _committedBoxPreview;
    private Vector3Int _boxOrigin;
    private Vector3Int _boxCorner;
    private int _boxPlane;

    private static bool IsBox(Tilemap3DPaintMode mode) =>
        mode is Tilemap3DPaintMode.BoxFill or Tilemap3DPaintMode.BoxErase;

    private static bool IsErase(Tilemap3DPaintMode mode) =>
        mode is Tilemap3DPaintMode.Erase or Tilemap3DPaintMode.BoxErase;

    private void BeginBox(Vector3Int cell)
    {
        _boxOrigin = _boxCorner = cell;
        _boxPlane = Coordinate(cell, FloorDimension);
        _box = new BoundsInt(cell, Vector3Int.One);
    }

    private void UpdateBox(in ToolPointerEvent pointer)
    {
        Vector3Int? next;
        if (pointer.Modifiers.HasFlag(ToolModifiers.Shift))
            next = ExtendBoxAxis(pointer.Ray);
        else
        {
            var origin = Vector3.Transform(pointer.Ray.Origin, _worldToLocal);
            var direction = Vector3.TransformNormal(pointer.Ray.Direction, _worldToLocal);
            next = Floor(origin, direction, _boxPlane);
            if (next is { } cell)
                next = WithCoordinate(cell, FloorDimension, Coordinate(_boxCorner, FloorDimension));
        }
        if (next is not { } corner)
            return;
        var min = Vector3Int.Min(_boxOrigin, corner);
        var max = Vector3Int.Max(_boxOrigin, corner);
        long x = (long)max.X - min.X + 1;
        long y = (long)max.Y - min.Y + 1;
        long z = (long)max.Z - min.Z + 1;
        if (
            x > int.MaxValue
            || y > int.MaxValue
            || z > int.MaxValue
            || max.X == int.MaxValue
            || max.Y == int.MaxValue
            || max.Z == int.MaxValue
        )
            return;
        _box = new BoundsInt(min, new((int)x, (int)y, (int)z));
        _boxCorner = corner;
        _cursor = corner;
    }

    private Vector3Int? ExtendBoxAxis(Ray ray)
    {
        int axis = FloorDimension;
        Vector3 origin = World(Vector(_boxCorner) + new Vector3(0.5f));
        Vector3 along = Vector3.TransformNormal(Axis(Vector3.Zero, axis, 1) * _cellSize, _localToWorld);
        Vector3 relative = ray.Origin - origin;
        float aa = Vector3.Dot(along, along);
        float dd = Vector3.Dot(ray.Direction, ray.Direction);
        float ad = Vector3.Dot(along, ray.Direction);
        float aw = Vector3.Dot(along, relative);
        float dw = Vector3.Dot(ray.Direction, relative);
        float denominator = aa * dd - ad * ad;
        if (!float.IsFinite(denominator) || denominator <= aa * dd * 0.000001f)
            return null;
        float distance = (ad * aw - aa * dw) / denominator;
        float coordinate = Coordinate(_boxCorner, axis) + 0.5f + (aw * dd - ad * dw) / denominator;
        if (
            !float.IsFinite(coordinate)
            || !float.IsFinite(distance)
            || distance < 0
            || coordinate <= int.MinValue
            || coordinate >= int.MaxValue - 1f
        )
            return null;
        return WithCoordinate(_boxCorner, axis, (int)MathF.Floor(coordinate));
    }

    private static int Coordinate(Vector3Int value, int axis) =>
        axis == 0 ? value.X
        : axis == 1 ? value.Y
        : value.Z;

    private static Vector3Int WithCoordinate(Vector3Int value, int axis, int coordinate) =>
        axis switch
        {
            0 => new(coordinate, value.Y, value.Z),
            1 => new(value.X, coordinate, value.Z),
            _ => new(value.X, value.Y, coordinate),
        };

    private static bool SmallBox(BoundsInt bounds) =>
        bounds.Size.X <= 64
        && bounds.Size.Y <= 64
        && bounds.Size.Z <= 64
        && (long)bounds.Size.X * bounds.Size.Y * bounds.Size.Z <= 64;

    protected override void OnDraw(ToolDrawContext draw)
    {
        if (_data is null || !_invertible)
            return;
        bool pending = !_stroking && (_committedPreview.Count > 0 || _committedBoxPreview is not null);
        var mode =
            _stroking ? _strokeMode
            : pending ? _previewMode
            : Brush.Mode;
        // The cursor in the editor theme's danger color at 0.8 opacity when
        // erasing, otherwise in its accent at 0.65; tile ghosts at 0.3.
        var color = IsErase(mode)
            ? new Color(0xff / 255f, 0x63 / 255f, 0x69 / 255f, 0.8f)
            : new Color(0x6e / 255f, 0x94 / 255f, 0xcc / 255f, 0.65f);
        if (_cursor is { } cell)
        {
            DrawFloor(draw, cell);
            DrawBounds(draw, new BoundsInt(cell, Vector3Int.One), color);
        }
        var cells =
            _stroking ? _stroke
            : pending ? _committedPreview
            : _cursor is { } atCursor ? new HashSet<Vector3Int> { atCursor }
            : new HashSet<Vector3Int>();
        var tile = Tiles.FirstOrDefault(tile =>
            tile.Id
            == (
                _stroking ? _strokeTile
                : pending ? _previewTile
                : Brush.TileId
            )
        );
        var bounds =
            _stroking ? _box
            : pending ? _committedBoxPreview
            : null;
        if (bounds is { } area)
        {
            if (!SmallBox(area) || IsErase(mode) || tile is null)
                DrawBounds(draw, area, color);
            else
                foreach (var at in area.AllPositionsWithin)
                    DrawCell(at);
        }
        else
            foreach (var at in cells)
                DrawCell(at);

        void DrawCell(Vector3Int at)
        {
            if (
                mode is not (Tilemap3DPaintMode.Paint or Tilemap3DPaintMode.BoxFill)
                || tile is null
                || cells.Count > 64
            )
                DrawBounds(draw, new BoundsInt(at, Vector3Int.One), color);
            else
                foreach (var part in tile.Parts)
                    draw.Mesh(
                        new AssetRef<MeshAsset>(AssetId.Parse(part.Mesh)),
                        part.Matrix
                            * (
                                _stroking ? _strokeOrientation
                                : pending ? _previewOrientation
                                : Brush.Orientation
                            ).ToMatrix()
                            * Matrix4x4.CreateTranslation((Vector(at) + _anchor) * _cellSize)
                            * _localToWorld,
                        new Color(color.R, color.G, color.B, 0.3f)
                    );
        }
    }

    private void DrawFloor(ToolDrawContext draw, Vector3Int cursorCell)
    {
        int normal = FloorDimension;
        int first = (normal + 1) % 3;
        int second = (normal + 2) % 3;
        var center = Vector(cursorCell);
        center = Axis(center, normal, Brush.FloorLevel);
        for (int offset = -16; offset <= 16; offset++)
        {
            float alpha = 0.35f * (1f - MathF.Abs(offset) / 17f);
            var tint = new Color(0.5f, 0.65f, 0.8f, alpha);
            var at = Axis(center, first, Component(center, first) + offset);
            FloorLine(at, second);
            at = Axis(center, second, Component(center, second) + offset);
            FloorLine(at, first);
            void FloorLine(Vector3 from, int along) =>
                draw.Line(
                    World(Axis(from, along, Component(from, along) - 16)),
                    World(Axis(from, along, Component(from, along) + 16)),
                    tint,
                    overlay: false
                );
        }
    }

    private void DrawBounds(ToolDrawContext draw, BoundsInt bounds, Color color)
    {
        Vector3 min = Vector(bounds.Min);
        Vector3 max = Vector(bounds.Max);
        for (int axis = 0; axis < 3; axis++)
        for (int corner = 0; corner < 4; corner++)
        {
            int other = (axis + 1) % 3;
            int last = (axis + 2) % 3;
            var from = Axis(
                Axis(min, other, (corner & 1) == 0 ? Component(min, other) : Component(max, other)),
                last,
                (corner & 2) == 0 ? Component(min, last) : Component(max, last)
            );
            draw.Line(World(from), World(Axis(from, axis, Component(max, axis))), color);
        }
    }

    private Vector3 World(Vector3 cell) => Vector3.Transform(cell * _cellSize, _localToWorld);

    private static Vector3 Axis(Vector3 value, int axis, float amount) =>
        axis switch
        {
            0 => value with { X = amount },
            1 => value with { Y = amount },
            _ => value with { Z = amount },
        };
}
