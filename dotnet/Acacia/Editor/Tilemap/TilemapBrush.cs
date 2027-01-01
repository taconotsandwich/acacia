using Acacia.Engine;

namespace Acacia.Editor.Tilemap;

public sealed class TilemapBrush
{
    private const string ManagedRouteOwner = "Acacia.Editor.Tilemap.TilemapBrush";
    private static readonly Dictionary<string, ITilemapBrushTransformAdapter> Transforms = new(StringComparer.Ordinal);

    public static TilemapBrush Current { get; } = new();
    private int _tileId = -1;
    private TilemapPaintMode _mode;
    private int _autoTileSet = -1;
    private int _autoTileTerrain = -1;
    public event Action? Changed;

    private TilemapBrush() { }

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
    private static void Connect()
    {
        Current.Changed += NotifyHost;
        var routes = EditorApi.NativeHost.Routes;
        routes.Register(RouteIds.EDITOR_SESSION_TILEMAP_BRUSH_GET_STATE, ManagedRouteOwner, GetStateRoute);
        routes.Register(RouteIds.EDITOR_SESSION_TILEMAP_BRUSH_SET_STATE, ManagedRouteOwner, SetStateRoute);
    }

    [OnCodeDeinitializing]
    private static void Disconnect()
    {
        Current.Changed -= NotifyHost;
        EditorApi.NativeHost.Routes.UnregisterOwner(ManagedRouteOwner);
    }

    private static EditorHostResponse GetStateRoute(IReadOnlyDictionary<string, EditorHostWireValue> arguments) =>
        EditorHostResponse.Success(Current.Snapshot(OptionalDimension(arguments)));

    private static EditorHostResponse SetStateRoute(IReadOnlyDictionary<string, EditorHostWireValue> arguments)
    {
        string? dimension = OptionalDimension(arguments);
        var state = ManagedEditorRouteHost.RequiredArgument(arguments, "state").AsObject();
        int tileId = checked((int)ManagedEditorRouteHost.RequiredArgument(state, "tileId").AsI64());
        int mode = checked((int)ManagedEditorRouteHost.RequiredArgument(state, "mode").AsI64());
        int autoTileSet =
            state.TryGetValue("autoTileSet", out var setVal) && setVal.Kind != EditorHostWireValueKind.Null
                ? checked((int)setVal.AsI64())
                : -1;
        int autoTileTerrain =
            state.TryGetValue("autoTileTerrain", out var terrainVal) && terrainVal.Kind != EditorHostWireValueKind.Null
                ? checked((int)terrainVal.AsI64())
                : -1;
        IReadOnlyDictionary<string, EditorHostWireValue>? transform =
            state.TryGetValue("transform", out var transformVal) && transformVal.Kind != EditorHostWireValueKind.Null
                ? transformVal.AsObject()
                : null;
        Current.Apply(tileId, mode, autoTileSet, autoTileTerrain, dimension, transform);
        return EditorHostResponse.Success(Current.Snapshot(dimension));
    }

    private static string? OptionalDimension(IReadOnlyDictionary<string, EditorHostWireValue> arguments) =>
        arguments.TryGetValue("dimension", out var dimValue) && dimValue.Kind != EditorHostWireValueKind.Null
            ? dimValue.AsString()
            : null;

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
        var nextMode = (TilemapPaintMode)paintMode;
        if (!EnumGuards.IsDefined(nextMode))
            throw new ArgumentOutOfRangeException(nameof(paintMode));
        if (autoTileSet < -1)
            throw new ArgumentOutOfRangeException(nameof(autoTileSet));
        if (autoTileTerrain < -1)
            throw new ArgumentOutOfRangeException(nameof(autoTileTerrain));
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
