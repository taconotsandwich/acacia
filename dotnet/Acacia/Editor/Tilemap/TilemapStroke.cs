using Acacia.Editor.Authoring;

namespace Acacia.Editor.Tilemap;

internal static class TilemapStroke
{
    internal static TilemapPaintMode EffectiveMode(TilemapPaintMode brushMode, ToolPointerButton button) =>
        button == ToolPointerButton.Secondary && brushMode == TilemapPaintMode.Paint
            ? TilemapPaintMode.Erase
            : brushMode;

    internal static bool IsBox(TilemapPaintMode mode) => mode is TilemapPaintMode.BoxFill or TilemapPaintMode.BoxErase;

    internal static bool IsErase(TilemapPaintMode mode) => mode is TilemapPaintMode.Erase or TilemapPaintMode.BoxErase;
}

internal sealed class TilemapStroke<TCell, TBounds, TTransform>
    where TCell : notnull
    where TBounds : struct
{
    private readonly HashSet<TCell> _cells = new();
    private readonly HashSet<TCell> _committedCells = new();
    private TBounds? _boxBounds;
    private TBounds? _committedBoxBounds;

    internal bool IsActive { get; private set; }
    internal TilemapPaintMode Mode { get; private set; }
    internal int TileId { get; private set; } = -1;
    internal int AutoTileSet { get; private set; } = -1;
    internal int AutoTileTerrain { get; private set; } = -1;
    internal TTransform Transform { get; private set; } = default!;
    internal IReadOnlySet<TCell> Cells => _cells;
    internal TCell BoxOrigin { get; private set; } = default!;
    internal TCell BoxCorner { get; private set; } = default!;
    internal TBounds? BoxBounds => _boxBounds;

    internal bool HasCommittedPreview => _committedCells.Count > 0 || _committedBoxBounds is not null;
    internal IReadOnlySet<TCell> CommittedCells => _committedCells;
    internal TBounds? CommittedBoxBounds => _committedBoxBounds;
    internal int CommittedTileId { get; private set; } = -1;
    internal TTransform CommittedTransform { get; private set; } = default!;
    internal TilemapPaintMode CommittedMode { get; private set; }

    internal void Begin(
        TilemapPaintMode mode,
        int tileId,
        int autoTileSet,
        int autoTileTerrain,
        TTransform transform,
        TCell cell,
        TBounds? initialBoxBounds
    )
    {
        Cancel();
        IsActive = true;
        Mode = mode;
        TileId = TilemapStroke.IsErase(mode) ? -1 : tileId;
        AutoTileSet = autoTileSet;
        AutoTileTerrain = autoTileTerrain;
        Transform = transform;
        if (TilemapStroke.IsBox(mode))
        {
            BoxOrigin = cell;
            BoxCorner = cell;
            _boxBounds = initialBoxBounds;
        }
        else
            _cells.Add(cell);
    }

    internal void AddCell(TCell cell)
    {
        if (IsActive && !TilemapStroke.IsBox(Mode))
            _cells.Add(cell);
    }

    internal void UpdateBox(TCell corner, TBounds bounds)
    {
        if (!IsActive || !TilemapStroke.IsBox(Mode))
            return;
        BoxCorner = corner;
        _boxBounds = bounds;
    }

    internal void RecordCommitted()
    {
        _committedCells.Clear();
        _committedCells.UnionWith(_cells);
        _committedBoxBounds = _boxBounds;
        CommittedTileId = TileId;
        CommittedTransform = Transform;
        CommittedMode = Mode;
    }

    internal void Cancel()
    {
        IsActive = false;
        _cells.Clear();
        _boxBounds = null;
    }

    internal void ClearCommittedPreview()
    {
        _committedCells.Clear();
        _committedBoxBounds = null;
    }
}
