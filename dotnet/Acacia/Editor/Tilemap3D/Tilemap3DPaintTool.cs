using System.Numerics;
using Acacia.Editor.Assets;
using Acacia.Editor.Authoring;
using Acacia.Editor.Inspection;
using Acacia.Editor.Tilemap;
using Acacia.Editor.Undo;
using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.Gizmos;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;
using Acacia.Engine.Rendering3D;
using Acacia.Engine.Tilemap3D;
using Acacia.Engine.UI;

namespace Acacia.Editor.Tilemap3D;

[EditorTool(
    "acacia.tilemap3d.paint",
    DisplayName = "Paint Tiles",
    ComponentTarget = typeof(Acacia.Engine.Tilemap3D.Tilemap3D),
    Icon = "builtin:tilemap-paint",
    Dimensions = EditorTargetDimensions.D3
)]
internal sealed class Tilemap3DPaintTool : TilemapPaintTool<Vector3Int, BoundsInt, Tilemap3DTransformState>
{
    private Tilemap3DTile[] _tiles = [];
    private TilemapPaletteTile[] _paletteTiles = [];
    private TilemapAutoTileSetInfo[] _autoTileSets = [];
    private AssetId _tilesetId;
    private ulong _autoTileSeed;
    private string _cellLayout = "Square";
    private string _staggerAxis = "Y";
    private string _staggerIndex = "Odd";
    private TileData3D? _data;
    private Vector3 _cellSize;
    private Vector3 _anchor;
    private Matrix4x4 _localToWorld;
    private Matrix4x4 _worldToLocal;
    private bool _invertible;
    private int _boxPlane;

    private static Tilemap3DTransform Transform3D => Tilemap3DTransform.Current;

    public override string Dimension => "3d";
    public override IReadOnlyList<TilemapPaletteTile> PaletteTiles => _paletteTiles;
    public override IReadOnlyList<TilemapAutoTileSetInfo> AutoTileSets => _autoTileSets;

    public override void ActivateFromPalette() => EditorToolRegistry.SetActive<Tilemap3DPaintTool>();

    protected override bool CanInteract => _data is not null && _invertible;

    protected override bool HasTile(int tileId) => _tiles.Any(tile => tile.Id == tileId);

    protected override Tilemap3DTransformState CaptureTransform() => Transform3D.SnapshotState();

    protected override bool IsAvailable() =>
        Selection.Nodes.Count == 1
        && Selection.Active is { } target
        && Inspector.GetComponentSchemas(target).Any(schema => schema.ComponentType == Tilemap3DValues.Component)
        && !Tilemap3DValues.Get(target, "Tileset").AssetValue.IsEmpty;

    protected override void OnActivated()
    {
        Tilemap3DTransform.EnsureRegistered();
        base.OnActivated();
    }

    protected override void ReleaseDimensionData()
    {
        _data?.Dispose();
        _data = null;
        _tiles = [];
        _paletteTiles = [];
        _autoTileSets = [];
        _tilesetId = default;
        _autoTileSeed = 0;
        _cellLayout = "Square";
        _staggerAxis = "Y";
        _staggerIndex = "Odd";
    }

    protected override void ReloadTarget(NodeRef target)
    {
        DataId = Tilemap3DValues.Get(target, "TileData").AssetValue;
        _data = DataId.IsEmpty ? new TileData3D() : Tilemap3DValues.DecodeSource(EditorAssets.ReadBytes(DataId));
        _tilesetId = Tilemap3DValues.Get(target, "Tileset").AssetValue;
        var tileset = Tilemap3DValues.Tileset(_tilesetId);
        _tiles = tileset.Tiles;
        _paletteTiles = _tiles.Select(tile => new TilemapPaletteTile(tile.Id, tile.Name, tile.Preview)).ToArray();
        _autoTileSets = tileset.AutoTileSets ?? [];
        _autoTileSeed = Tilemap3DValues.ReadAutoTileSeed(target);
        (_cellLayout, _staggerAxis, _staggerIndex) = Tilemap3DValues.ReadGridSettings(target);
        _cellSize = Tilemap3DValues.Vector(target, "CellSize");
        _anchor = Tilemap3DValues.Vector(target, "TileAnchor");
        _localToWorld = Tilemap3DValues.WorldMatrix(target);
        _invertible = Matrix4x4.Invert(_localToWorld, out _worldToLocal);
    }

    protected override Vector3Int? TryTarget(Ray ray, TilemapPaintMode mode)
    {
        var origin = Vector3.Transform(ray.Origin, _worldToLocal);
        var direction = Vector3.TransformNormal(ray.Direction, _worldToLocal);
        if (_data!.Raycast(origin, direction, _cellSize, float.PositiveInfinity, out var hit))
        {
            bool adjacent = mode is TilemapPaintMode.Paint or TilemapPaintMode.BoxFill;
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
        if (mode is TilemapPaintMode.Erase or TilemapPaintMode.Pick)
            return null;
        return Floor(origin, direction);
    }

    protected override void PickCell(Vector3Int cell)
    {
        var value = _data!.GetTile(cell);
        Brush.TileId = value.TileId;
        Transform3D.Orientation = value.Orientation;
        if (value.TileId >= 0 && _tiles.FirstOrDefault(tile => tile.Id == value.TileId)?.AutoTile is { } autoTile)
        {
            Brush.AutoTileSet = autoTile.Set;
            if (autoTile.Terrain is { } terrain)
                Brush.AutoTileTerrain = terrain;
        }
    }

    protected override BoundsInt? BeginBoxBounds(Vector3Int cell)
    {
        _boxPlane = Coordinate(cell, FloorDimension);
        return new BoundsInt(cell, Vector3Int.One);
    }

    protected override void UpdateBox(in ToolPointerEvent pointer)
    {
        Vector3Int? next;
        if (pointer.Modifiers.HasFlag(UIActionModifiers.Shift))
            next = ExtendBoxAxis(pointer.Ray);
        else
        {
            var origin = Vector3.Transform(pointer.Ray.Origin, _worldToLocal);
            var direction = Vector3.TransformNormal(pointer.Ray.Direction, _worldToLocal);
            next = Floor(origin, direction, _boxPlane);
            if (next is { } cell)
                next = WithCoordinate(cell, FloorDimension, Coordinate(Stroke.BoxCorner, FloorDimension));
        }
        if (next is not { } corner)
            return;
        var min = Vector3Int.Min(Stroke.BoxOrigin, corner);
        var max = Vector3Int.Max(Stroke.BoxOrigin, corner);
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
        Stroke.UpdateBox(corner, new BoundsInt(min, new((int)x, (int)y, (int)z)));
        Cursor = corner;
    }

    protected override bool ApplyStroke(NodeRef target)
    {
        if (_data is null)
            return false;
        byte[] before = _data.ToBytes();
        TileData3D? next = null;
        byte[] bytes;
        try
        {
            if (Stroke.Mode == TilemapPaintMode.AutoTile)
            {
                bytes = Stroke.IsAutoTileErase
                    ? Tilemap3DValues.AutoTileErase(
                        before,
                        _tilesetId,
                        _autoTileSeed,
                        Stroke.AutoTileSet,
                        Stroke.Cells,
                        _cellLayout,
                        _staggerAxis,
                        _staggerIndex
                    )
                    : Tilemap3DValues.AutoTileSet(
                        before,
                        _tilesetId,
                        _autoTileSeed,
                        Stroke.AutoTileSet,
                        Stroke.AutoTileTerrain,
                        Stroke.Cells,
                        _cellLayout,
                        _staggerAxis,
                        _staggerIndex
                    );
                next = TileData3D.FromBytes(bytes);
            }
            else
            {
                next = TileData3D.FromBytes(before);
                if (Stroke.BoxBounds is { } bounds)
                    next.BoxFill(bounds, Stroke.TileId, Stroke.Transform.Orientation);
                else
                    foreach (var cell in Stroke.Cells)
                        next.SetTile(cell, Stroke.TileId, Stroke.Transform.Orientation);
                bytes = next.ToBytes();
            }
        }
        catch (ArgumentException error)
        {
            next?.Dispose();
            EditorReports.Warn(error.Message);
            return false;
        }
        catch (EditorHostException error)
            when (error.Kind is EditorHostErrorKind.InvalidArguments or EditorHostErrorKind.Validation)
        {
            next?.Dispose();
            EditorReports.Warn(error.Message);
            return false;
        }
        using (next)
        {
            if (bytes.AsSpan().SequenceEqual(before))
                return false;
            string path = DataId.IsEmpty
                ? TilemapPaintToolHost.ResolveNewDataPath("3d", WorldNodes.GetNode(target).Name)
                : EditorAssets.GetPath(DataId);
            using var scope = EditorUndo.BeginOperationScope("Paint tiles");
            var written = EditorAssets.WriteBytes(path, Tilemap3DValues.EncodeSource(next), "Paint tiles");
            if (DataId.IsEmpty)
                Tilemap3DValues.Set(target, "TileData", PropertyValue.Asset(written));
            scope.Complete();
            DataId = written;
            _data.Dispose();
            _data = TileData3D.FromBytes(bytes);
            return true;
        }
    }

    protected override ToolResponse OnDimensionKey(in ToolKeyEvent e)
    {
        int turn = e.Modifiers.HasFlag(UIActionModifiers.Shift) ? -1 : 1;
        switch (e.Key)
        {
            case Acacia.Engine.Input.Key.KeyA:
                Transform3D.Orientation = Transform3D.Orientation.RotateX(turn);
                return ToolResponse.Handled;
            case Acacia.Engine.Input.Key.KeyS:
                Transform3D.Orientation = Transform3D.Orientation.RotateY(turn);
                return ToolResponse.Handled;
            case Acacia.Engine.Input.Key.KeyD:
                Transform3D.Orientation = Transform3D.Orientation.RotateZ(turn);
                return ToolResponse.Handled;
            case Acacia.Engine.Input.Key.KeyW:
                Transform3D.Orientation = CellOrientation.Identity;
                return ToolResponse.Handled;
            case Acacia.Engine.Input.Key.KeyQ:
                if (Transform3D.FloorLevel > int.MinValue)
                    Transform3D.FloorLevel--;
                return ToolResponse.Handled;
            case Acacia.Engine.Input.Key.KeyE:
                if (Transform3D.FloorLevel < int.MaxValue - 1)
                    Transform3D.FloorLevel++;
                return ToolResponse.Handled;
            case Acacia.Engine.Input.Key.KeyZ:
                Transform3D.FloorAxis = CellAxis.PositiveX;
                return ToolResponse.Handled;
            case Acacia.Engine.Input.Key.KeyX:
                Transform3D.FloorAxis = CellAxis.PositiveY;
                return ToolResponse.Handled;
            case Acacia.Engine.Input.Key.KeyC:
                Transform3D.FloorAxis = CellAxis.PositiveZ;
                return ToolResponse.Handled;
            default:
                return ToolResponse.Ignored;
        }
    }

    protected override void OnDraw(ToolDrawContext draw)
    {
        if (_data is null || !_invertible)
            return;
        bool pending = !Stroke.IsActive && Stroke.HasCommittedPreview;
        var mode =
            Stroke.IsActive ? Stroke.Mode
            : pending ? Stroke.CommittedMode
            : Brush.Mode;
        bool isErase =
            TilemapStroke.IsErase(mode)
            || (
                mode == TilemapPaintMode.AutoTile
                && (Stroke.IsActive ? Stroke.IsAutoTileErase : pending && Stroke.CommittedIsAutoTileErase)
            );
        var color = isErase
            ? new Color(0xff / 255f, 0x63 / 255f, 0x69 / 255f, 0.8f)
            : new Color(0x6e / 255f, 0x94 / 255f, 0xcc / 255f, 0.65f);
        if (Cursor is { } cell)
        {
            DrawFloor(draw, cell);
            DrawBounds(draw, new BoundsInt(cell, Vector3Int.One), color);
        }
        IReadOnlySet<Vector3Int> cells =
            Stroke.IsActive ? Stroke.Cells
            : pending ? Stroke.CommittedCells
            : Cursor is { } atCursor ? new HashSet<Vector3Int> { atCursor }
            : new HashSet<Vector3Int>();
        int previewTileId =
            Stroke.IsActive ? Stroke.TileId
            : pending ? Stroke.CommittedTileId
            : Brush.TileId;
        var previewOrientation =
            Stroke.IsActive ? Stroke.Transform.Orientation
            : pending ? Stroke.CommittedTransform.Orientation
            : Transform3D.Orientation;
        var tile = _tiles.FirstOrDefault(candidate => candidate.Id == previewTileId);
        var bounds =
            Stroke.IsActive ? Stroke.BoxBounds
            : pending ? Stroke.CommittedBoxBounds
            : null;
        if (bounds is { } area)
        {
            if (!SmallBox(area) || TilemapStroke.IsErase(mode) || tile is null)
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
            if (mode is not (TilemapPaintMode.Paint or TilemapPaintMode.BoxFill) || tile is null || cells.Count > 64)
                DrawBounds(draw, new BoundsInt(at, Vector3Int.One), color);
            else
                foreach (var part in tile.Parts)
                    draw.Mesh(
                        new AssetRef<MeshAsset>(AssetId.Parse(part.Mesh)),
                        part.Matrix
                            * previewOrientation.ToMatrix()
                            * Matrix4x4.CreateTranslation((Vector(at) + _anchor) * _cellSize)
                            * _localToWorld,
                        new Color(color.R, color.G, color.B, 0.3f)
                    );
        }
    }

    private Vector3Int? Floor(Vector3 origin, Vector3 direction, int? plane = null)
    {
        int axis = FloorDimension;
        int level = plane ?? Transform3D.FloorLevel;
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

    private Vector3Int? ExtendBoxAxis(Ray ray)
    {
        int axis = FloorDimension;
        Vector3 origin = World(Vector(Stroke.BoxCorner) + new Vector3(0.5f));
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
        float coordinate = Coordinate(Stroke.BoxCorner, axis) + 0.5f + (aw * dd - ad * dw) / denominator;
        if (
            !float.IsFinite(coordinate)
            || !float.IsFinite(distance)
            || distance < 0
            || coordinate <= int.MinValue
            || coordinate >= int.MaxValue - 1f
        )
            return null;
        return WithCoordinate(Stroke.BoxCorner, axis, (int)MathF.Floor(coordinate));
    }

    private int FloorDimension =>
        Transform3D.FloorAxis switch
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

    private void DrawFloor(ToolDrawContext draw, Vector3Int cursorCell)
    {
        int normal = FloorDimension;
        int first = (normal + 1) % 3;
        int second = (normal + 2) % 3;
        var center = Vector(cursorCell);
        center = Axis(center, normal, Transform3D.FloorLevel);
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
                    GizmoDepthMode.DepthTested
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
