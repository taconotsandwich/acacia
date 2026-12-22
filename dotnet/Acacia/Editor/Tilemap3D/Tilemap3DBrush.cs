using Acacia.Engine;
using Acacia.Engine.Tilemap3D;

namespace Acacia.Editor.Tilemap3D;

public sealed class Tilemap3DBrush
{
    public static Tilemap3DBrush Current { get; } = new();
    private int _tileId = -1;
    private CellOrientation _orientation;
    private Tilemap3DPaintMode _mode;
    private CellAxis _floorAxis = CellAxis.PositiveY;
    private int _floorLevel;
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
    public CellOrientation Orientation
    {
        get => _orientation;
        set => Set(ref _orientation, value);
    }
    public Tilemap3DPaintMode Mode
    {
        get => _mode;
        set
        {
            if (!EnumGuards.IsDefined(value))
                throw new ArgumentOutOfRangeException(nameof(value));
            Set(ref _mode, value);
        }
    }
    public CellAxis FloorAxis
    {
        get => _floorAxis;
        set
        {
            if (!EnumGuards.IsDefined(value))
                throw new ArgumentOutOfRangeException(nameof(value));
            Set(ref _floorAxis, value);
        }
    }
    public int FloorLevel
    {
        get => _floorLevel;
        set => Set(ref _floorLevel, value);
    }

    [OnCodeInitializing]
    private static void Connect() => Current.Changed += NotifyHost;

    [OnCodeDeinitializing]
    private static void Disconnect() => Current.Changed -= NotifyHost;

    private static void NotifyHost() => EditorApi.Invoke(RouteIds.EDITOR_SESSION_TILEMAP3D_BRUSH_CHANGED);

    internal void Apply(int tile, int rotation, int paintMode, int axis, int level)
    {
        if (tile < -1)
            throw new ArgumentOutOfRangeException(nameof(tile));
        var nextOrientation = new CellOrientation(rotation);
        var nextMode = (Tilemap3DPaintMode)paintMode;
        var nextAxis = (CellAxis)axis;
        if (!EnumGuards.IsDefined(nextMode))
            throw new ArgumentOutOfRangeException(nameof(paintMode));
        if (axis < 0 || axis > byte.MaxValue || !EnumGuards.IsDefined(nextAxis))
            throw new ArgumentOutOfRangeException(nameof(axis));
        bool changed =
            _tileId != tile
            || _orientation != nextOrientation
            || _mode != nextMode
            || _floorAxis != nextAxis
            || _floorLevel != level;
        _tileId = tile;
        _orientation = nextOrientation;
        _mode = nextMode;
        _floorAxis = nextAxis;
        _floorLevel = level;
        if (changed)
            Changed?.Invoke();
    }

    private void Set<T>(ref T field, T value)
    {
        if (EqualityComparer<T>.Default.Equals(field, value))
            return;
        field = value;
        Changed?.Invoke();
    }
}
