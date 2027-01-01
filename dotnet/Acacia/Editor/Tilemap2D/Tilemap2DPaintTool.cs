using System.Numerics;
using Acacia.Editor.Assets;
using Acacia.Editor.Authoring;
using Acacia.Editor.Inspection;
using Acacia.Editor.Tilemap;
using Acacia.Editor.Undo;
using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Tilemap2D;

namespace Acacia.Editor.Tilemap2D;

[EditorTool(
    "acacia.tilemap2d.paint",
    DisplayName = "Paint Tiles",
    ComponentTarget = typeof(Acacia.Engine.Tilemap2D.Tilemap2D),
    Icon = "builtin:tilemap-paint",
    Dimensions = EditorTargetDimensions.D2
)]
internal sealed class Tilemap2DPaintTool : TilemapPaintTool<Vector2Int, RectInt, Tilemap2DTransformState>
{
    private const int MaxDetailedPreviewCells = 64;

    private Tilemap2DTile[] _tiles = [];
    private TilemapPaletteTile[] _paletteTiles = [];
    private TilemapAutoTileSetInfo[] _autoTileSets = [];
    private AssetId _tilesetId;
    private ulong _autoTileSeed;
    private TileData2D? _data;
    private Tilemap2DGridSettings _grid;
    private Vector2 _origin;

    private static Tilemap2DTransform Transform2D => Tilemap2DTransform.Current;

    public override string Dimension => "2d";
    public override IReadOnlyList<TilemapPaletteTile> PaletteTiles => _paletteTiles;
    public override IReadOnlyList<TilemapAutoTileSetInfo> AutoTileSets => _autoTileSets;

    public override void ActivateFromPalette() => EditorToolRegistry.SetActive<Tilemap2DPaintTool>();

    protected override bool CanInteract => _data is not null && _grid.TileWidth > 0 && _grid.TileHeight > 0;

    protected override bool HasTile(int tileId) => _tiles.Any(tile => tile.Id == tileId);

    protected override Tilemap2DTransformState CaptureTransform() => Transform2D.SnapshotState();

    protected override bool IsAvailable() =>
        Selection.Nodes.Count == 1
        && Selection.Active is { } target
        && Inspector.GetComponentSchemas(target).Any(schema => schema.ComponentType == Tilemap2DValues.Component)
        && !Tilemap2DValues.Get(target, "Tileset").AssetValue.IsEmpty;

    protected override void OnActivated()
    {
        Tilemap2DTransform.EnsureRegistered();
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
        _grid = default;
    }

    protected override void ReloadTarget(NodeRef target)
    {
        DataId = Tilemap2DValues.Get(target, "TileData").AssetValue;
        _data = DataId.IsEmpty ? new TileData2D() : TileData2D.FromBytes(EditorAssets.ReadBytes(DataId));
        _tilesetId = Tilemap2DValues.Get(target, "Tileset").AssetValue;
        var tileset = Tilemap2DValues.Tileset(_tilesetId);
        _tiles = tileset.Tiles;
        _paletteTiles = _tiles.Select(tile => new TilemapPaletteTile(tile.Id, tile.Name, tile.Preview)).ToArray();
        _autoTileSets = tileset.AutoTileSets ?? [];
        _autoTileSeed = Tilemap2DValues.ReadAutoTileSeed(target);
        _grid = Tilemap2DValues.ReadGridSettings(target, tileset);
        _origin = Tilemap2DValues.WorldOrigin(target);
    }

    protected override Vector2Int? TryTarget(Ray ray, TilemapPaintMode mode)
    {
        if (MathF.Abs(ray.Direction.Z) < 0.000001f)
            return null;
        float distance = -ray.Origin.Z / ray.Direction.Z;
        if (!float.IsFinite(distance) || distance < 0f)
            return null;
        var local = new Vector2(
            ray.Origin.X + distance * ray.Direction.X - _origin.X,
            ray.Origin.Y + distance * ray.Direction.Y - _origin.Y
        );
        if (!float.IsFinite(local.X) || !float.IsFinite(local.Y))
            return null;
        var cell = Tilemap2DValues.CellAt(local, _grid);
        if (cell.X == int.MaxValue || cell.Y == int.MaxValue)
            return null;
        return cell;
    }

    protected override void PickCell(Vector2Int cell)
    {
        var value = _data!.GetTile(cell);
        Brush.TileId = value.TileId;
        Transform2D.FlipHorizontal = value.FlipHorizontal;
        Transform2D.FlipVertical = value.FlipVertical;
        Transform2D.FlipDiagonal = value.FlipDiagonal;
        Transform2D.Tint = value.Tint;
        if (value.TileId >= 0 && _tiles.FirstOrDefault(tile => tile.Id == value.TileId)?.AutoTile is { } autoTile)
        {
            Brush.AutoTileSet = autoTile.Set;
            if (autoTile.Terrain is { } terrain)
                Brush.AutoTileTerrain = terrain;
        }
    }

    protected override RectInt? BeginBoxBounds(Vector2Int cell) => new RectInt(cell, Vector2Int.One);

    protected override void UpdateBox(in ToolPointerEvent pointer)
    {
        if (TryTarget(pointer.Ray, Stroke.Mode) is not { } corner)
            return;
        var min = Vector2Int.Min(Stroke.BoxOrigin, corner);
        var max = Vector2Int.Max(Stroke.BoxOrigin, corner);
        long width = (long)max.X - min.X + 1;
        long height = (long)max.Y - min.Y + 1;
        if (width > int.MaxValue || height > int.MaxValue || max.X == int.MaxValue || max.Y == int.MaxValue)
            return;
        Stroke.UpdateBox(corner, new RectInt(min, new Vector2Int((int)width, (int)height)));
        Cursor = corner;
    }

    protected override bool ApplyStroke(NodeRef target)
    {
        if (_data is null)
            return false;
        var value =
            Stroke.TileId < 0
                ? TileCell2D.Empty
                : TileCell2D.Transformed(
                    Stroke.TileId,
                    Stroke.Transform.FlipHorizontal,
                    Stroke.Transform.FlipVertical,
                    Stroke.Transform.FlipDiagonal
                ) with
                {
                    Tint = Stroke.Transform.Tint,
                };
        byte[] before = _data.ToBytes();
        TileData2D? next = null;
        byte[] bytes;
        try
        {
            next =
                Stroke.Mode == TilemapPaintMode.AutoTile
                    ? TileData2D.FromBytes(
                        Stroke.IsAutoTileErase
                            ? Tilemap2DValues.AutoTileErase(
                                before,
                                _tilesetId,
                                _autoTileSeed,
                                Stroke.AutoTileSet,
                                Stroke.Cells,
                                _grid
                            )
                            : Tilemap2DValues.AutoTileSet(
                                before,
                                _tilesetId,
                                _autoTileSeed,
                                Stroke.AutoTileSet,
                                Stroke.AutoTileTerrain,
                                Stroke.Cells,
                                _grid
                            )
                    )
                : Stroke.BoxBounds is { } area ? TileData2D.FromBytes(Tilemap2DValues.BoxFill(before, area, value))
                : ApplyCells(before, value);
            bytes = next.ToBytes();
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
                ? TilemapPaintToolHost.ResolveNewDataPath("2d", WorldNodes.GetNode(target).Name)
                : EditorAssets.GetPath(DataId);
            using var scope = EditorUndo.BeginOperationScope("Paint tiles");
            var written = EditorAssets.WriteTileData2D(path, next, "Paint tiles");
            if (DataId.IsEmpty)
                Tilemap2DValues.Set(target, "TileData", PropertyValue.Asset(written));
            scope.Complete();
            DataId = written;
            _data.Dispose();
            _data = TileData2D.FromBytes(bytes);
            return true;
        }
    }

    private TileData2D ApplyCells(byte[] before, TileCell2D value)
    {
        var next = TileData2D.FromBytes(before);
        foreach (var cell in Stroke.Cells)
            next.SetTile(cell, value);
        return next;
    }

    protected override ToolResponse OnDimensionKey(in ToolKeyEvent e)
    {
        switch (e.Key)
        {
            case Acacia.Engine.Input.Key.KeyH:
                Transform2D.FlipHorizontal = !Transform2D.FlipHorizontal;
                return ToolResponse.Handled;
            case Acacia.Engine.Input.Key.KeyV:
                Transform2D.FlipVertical = !Transform2D.FlipVertical;
                return ToolResponse.Handled;
            case Acacia.Engine.Input.Key.KeyD:
                Transform2D.FlipDiagonal = !Transform2D.FlipDiagonal;
                return ToolResponse.Handled;
            case Acacia.Engine.Input.Key.KeyW:
                Transform2D.Reset();
                return ToolResponse.Handled;
            case Acacia.Engine.Input.Key.BracketLeft:
                if (Transform2D.Tint > 0)
                    Transform2D.Tint--;
                return ToolResponse.Handled;
            case Acacia.Engine.Input.Key.BracketRight:
                if (Transform2D.Tint < byte.MaxValue)
                    Transform2D.Tint++;
                return ToolResponse.Handled;
            default:
                return ToolResponse.Ignored;
        }
    }

    protected override void OnDraw(ToolDrawContext draw)
    {
        if (!CanInteract)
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
        var fillColor = new Color(color.R, color.G, color.B, 0.25f);
        int previewTileId =
            Stroke.IsActive ? Stroke.TileId
            : pending ? Stroke.CommittedTileId
            : Brush.TileId;
        bool showFill =
            (mode is TilemapPaintMode.Paint or TilemapPaintMode.BoxFill && HasTile(previewTileId))
            || (
                mode == TilemapPaintMode.AutoTile
                && !isErase
                && HasAutoTileTerrain(Brush.AutoTileSet, Brush.AutoTileTerrain)
            );

        if (Cursor is { } cell)
            DrawPolygonOutline(draw, Tilemap2DValues.CellOutline(cell, _grid), color);

        var bounds =
            Stroke.IsActive ? Stroke.BoxBounds
            : pending ? Stroke.CommittedBoxBounds
            : null;
        if (bounds is { } area)
        {
            var polygons = Tilemap2DValues.BoxPreview(area, _grid);
            bool fillEach = showFill && SmallBox(area);
            foreach (var polygon in polygons)
            {
                if (fillEach)
                    DrawPolygonFill(draw, polygon, fillColor);
                DrawPolygonOutline(draw, polygon, color);
            }
            return;
        }

        IReadOnlySet<Vector2Int> cells =
            Stroke.IsActive ? Stroke.Cells
            : pending ? Stroke.CommittedCells
            : Cursor is { } atCursor ? new HashSet<Vector2Int> { atCursor }
            : new HashSet<Vector2Int>();
        if (cells.Count == 0)
            return;
        if (cells.Count <= MaxDetailedPreviewCells)
        {
            var polygons = Tilemap2DValues.CellsPreview(cells, _grid);
            foreach (var polygon in polygons)
            {
                if (showFill)
                    DrawPolygonFill(draw, polygon, fillColor);
                DrawPolygonOutline(draw, polygon, color);
            }
        }
        else if (TryBoundingRect(cells, out var envelope))
        {
            foreach (var polygon in Tilemap2DValues.BoxPreview(envelope, _grid))
                DrawPolygonOutline(draw, polygon, color);
        }
    }

    private static bool SmallBox(RectInt area) =>
        area.Size.X <= MaxDetailedPreviewCells
        && area.Size.Y <= MaxDetailedPreviewCells
        && (long)area.Size.X * area.Size.Y <= MaxDetailedPreviewCells;

    private static bool TryBoundingRect(IReadOnlySet<Vector2Int> cells, out RectInt rect)
    {
        bool any = false;
        Vector2Int min = default;
        Vector2Int max = default;
        foreach (var cell in cells)
        {
            if (!any)
            {
                min = cell;
                max = cell;
                any = true;
            }
            else
            {
                min = Vector2Int.Min(min, cell);
                max = Vector2Int.Max(max, cell);
            }
        }
        long width = (long)max.X - min.X + 1;
        long height = (long)max.Y - min.Y + 1;
        if (!any || width > int.MaxValue || height > int.MaxValue || max.X == int.MaxValue || max.Y == int.MaxValue)
        {
            rect = default;
            return false;
        }
        rect = new RectInt(min, new Vector2Int((int)width, (int)height));
        return true;
    }

    private void DrawPolygonOutline(ToolDrawContext draw, float[][] polygon, Color color)
    {
        if (polygon.Length < 2)
            return;
        for (int index = 0; index < polygon.Length; index++)
        {
            var from = World(polygon[index]);
            var to = World(polygon[(index + 1) % polygon.Length]);
            draw.Line(from, to, color);
        }
    }

    private void DrawPolygonFill(ToolDrawContext draw, float[][] polygon, Color color)
    {
        if (polygon.Length < 3)
            return;
        var anchor = World(polygon[0]);
        for (int index = 1; index + 1 < polygon.Length; index++)
            draw.Triangle(anchor, World(polygon[index]), World(polygon[index + 1]), color);
    }

    private Vector3 World(float[] local) => new(_origin.X + local[0], _origin.Y + local[1], 0f);
}
