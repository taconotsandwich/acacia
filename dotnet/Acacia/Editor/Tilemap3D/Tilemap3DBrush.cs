using Acacia.Engine;
using Acacia.Engine.Tilemap3D;

namespace Acacia.Editor;

public sealed class Tilemap3DBrush
{
    public static Tilemap3DBrush Current { get; } = new();
    private int tileId = -1;
    private CellOrientation orientation;
    private Tilemap3DPaintMode mode;
    private CellAxis floorAxis = CellAxis.PositiveY;
    private int floorLevel;
    public event Action? Changed;

    public int TileId
    {
        get => tileId;
        set
        {
            if (value < -1)
                throw new ArgumentOutOfRangeException(nameof(value));
            Set(ref tileId, value);
        }
    }
    public CellOrientation Orientation
    {
        get => orientation;
        set => Set(ref orientation, value);
    }
    public Tilemap3DPaintMode Mode
    {
        get => mode;
        set
        {
            if (!EnumGuards.IsDefined(value))
                throw new ArgumentOutOfRangeException(nameof(value));
            Set(ref mode, value);
        }
    }
    public CellAxis FloorAxis
    {
        get => floorAxis;
        set
        {
            if (!EnumGuards.IsDefined(value))
                throw new ArgumentOutOfRangeException(nameof(value));
            Set(ref floorAxis, value);
        }
    }
    public int FloorLevel
    {
        get => floorLevel;
        set => Set(ref floorLevel, value);
    }

    [OnCodeInitializing]
    private static void Connect() => Current.Changed += NotifyHost;

    [OnCodeDeinitializing]
    private static void Disconnect() => Current.Changed -= NotifyHost;

    private static void NotifyHost() => EditorApi.Invoke(EditorRoutes.TILEMAP3D_BRUSH_CHANGED);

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
            tileId != tile
            || orientation != nextOrientation
            || mode != nextMode
            || floorAxis != nextAxis
            || floorLevel != level;
        tileId = tile;
        orientation = nextOrientation;
        mode = nextMode;
        floorAxis = nextAxis;
        floorLevel = level;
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
