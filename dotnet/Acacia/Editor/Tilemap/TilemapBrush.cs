using Acacia.Engine;

namespace Acacia.Editor.Tilemap;

public sealed class TilemapBrush
{
    private static readonly Dictionary<string, ITilemapBrushTransformAdapter> Transforms = new(StringComparer.Ordinal);

    public static TilemapBrush Current { get; } = new();
    private int _tileId = -1;
    private TilemapPaintMode _mode;
    private int _autoTileSet = -1;
    private int _autoTileTerrain = -1;
    public event Action? Changed;

    public int TileId
    {
        get => _tileId;
        set
        {
            if (value < -1)
                throw new ArgumentOutOfRangeException(nameof(value));
            Set(ref _tileId, value);
        }
    }

    public TilemapPaintMode Mode
    {
        get => _mode;
        set
        {
            if (!EnumGuards.IsDefined(value))
                throw new ArgumentOutOfRangeException(nameof(value));
            Set(ref _mode, value);
        }
    }

    public int AutoTileSet
    {
        get => _autoTileSet;
        set
        {
            if (value < -1)
                throw new ArgumentOutOfRangeException(nameof(value));
            Set(ref _autoTileSet, value);
        }
    }

    public int AutoTileTerrain
    {
        get => _autoTileTerrain;
        set
        {
            if (value < -1)
                throw new ArgumentOutOfRangeException(nameof(value));
            Set(ref _autoTileTerrain, value);
        }
    }

    internal static void RegisterTransform(string dimension, ITilemapBrushTransformAdapter adapter) =>
        Transforms[dimension] = adapter;

    internal static void UnregisterTransform(string dimension, ITilemapBrushTransformAdapter adapter)
    {
        if (Transforms.TryGetValue(dimension, out var current) && ReferenceEquals(current, adapter))
            Transforms.Remove(dimension);
    }

    internal static ITilemapBrushTransformAdapter RequireTransform(string dimension)
    {
        if (dimension is not ("2d" or "3d"))
            throw new ArgumentException($"Invalid tilemap dimension '{dimension}'.", nameof(dimension));
        if (!Transforms.TryGetValue(dimension, out var adapter))
            throw new InvalidOperationException($"Tilemap {dimension} transform is not available.");
        return adapter;
    }

    internal void NotifyChanged() => Changed?.Invoke();

    [OnCodeInitializing]
    private static void Connect() => Current.Changed += NotifyHost;

    [OnCodeDeinitializing]
    private static void Disconnect() => Current.Changed -= NotifyHost;

    private static void NotifyHost() => EditorApi.Invoke(RouteIds.EDITOR_SESSION_TILEMAP_BRUSH_CHANGED);

    internal void Apply(
        int tile,
        int paintMode,
        int autoTileSet,
        int autoTileTerrain,
        string? dimension,
        IReadOnlyDictionary<string, EditorHostWireValue>? transformFields
    )
    {
        if (tile < -1)
            throw new ArgumentOutOfRangeException(nameof(tile));
        if (autoTileSet < -1)
            throw new ArgumentOutOfRangeException(nameof(autoTileSet));
        if (autoTileTerrain < -1)
            throw new ArgumentOutOfRangeException(nameof(autoTileTerrain));
        var nextMode = (TilemapPaintMode)paintMode;
        if (!EnumGuards.IsDefined(nextMode))
            throw new ArgumentOutOfRangeException(nameof(paintMode));
        if (dimension is null && transformFields is not null)
            throw new ArgumentException("Transform state requires a tilemap dimension.", nameof(transformFields));
        ITilemapBrushTransformAdapter? adapter = null;
        object? parsedTransform = null;
        if (dimension is not null)
        {
            adapter = RequireTransform(dimension);
            if (transformFields is not null)
                parsedTransform = adapter.Parse(transformFields);
        }

        bool changed =
            _tileId != tile || _mode != nextMode || _autoTileSet != autoTileSet || _autoTileTerrain != autoTileTerrain;
        _tileId = tile;
        _mode = nextMode;
        _autoTileSet = autoTileSet;
        _autoTileTerrain = autoTileTerrain;
        if (adapter is not null && parsedTransform is not null)
            changed |= adapter.ApplyParsed(parsedTransform);
        if (changed)
            Changed?.Invoke();
    }

    internal Dictionary<string, object?> Snapshot(string? dimension)
    {
        var payload = new Dictionary<string, object?>(StringComparer.Ordinal)
        {
            ["tileId"] = _tileId,
            ["mode"] = (int)_mode,
            ["autoTileSet"] = _autoTileSet,
            ["autoTileTerrain"] = _autoTileTerrain,
        };
        if (dimension is not null)
            payload["transform"] = RequireTransform(dimension).ToWire();
        return payload;
    }

    private void Set<T>(ref T field, T value)
    {
        if (EqualityComparer<T>.Default.Equals(field, value))
            return;
        field = value;
        Changed?.Invoke();
    }
}
