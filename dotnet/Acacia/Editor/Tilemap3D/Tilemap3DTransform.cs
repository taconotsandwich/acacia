using Acacia.Editor.Tilemap;
using Acacia.Engine;
using Acacia.Engine.Tilemap3D;

namespace Acacia.Editor.Tilemap3D;

public sealed class Tilemap3DTransform
{
    private static readonly Adapter TransformAdapter = new();
    private static readonly Tilemap3DPaletteSection PaletteSection = new();

    public static Tilemap3DTransform Current { get; } = new();
    private CellOrientation _orientation;
    private CellAxis _floorAxis = CellAxis.PositiveY;
    private int _floorLevel;
    public event Action? Changed;

    private Tilemap3DTransform() { }

    public CellOrientation Orientation
    {
        get => _orientation;
        set => Set(ref _orientation, value);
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

    internal Tilemap3DTransformState SnapshotState() => new(_orientation, _floorAxis, _floorLevel);

    [OnCodeInitializing]
    internal static void EnsureRegistered()
    {
        TilemapBrush.RegisterTransform("3d", TransformAdapter);
        TilemapPaintToolHost.RegisterSection(PaletteSection);
    }

    [OnCodeDeinitializing]
    private static void Unregister()
    {
        TilemapBrush.UnregisterTransform("3d", TransformAdapter);
        TilemapPaintToolHost.UnregisterSection(PaletteSection);
    }

    private void Set<T>(ref T field, T value)
    {
        if (EqualityComparer<T>.Default.Equals(field, value))
            return;
        field = value;
        Changed?.Invoke();
        TilemapBrush.Current.NotifyChanged();
    }

    private bool ApplySilent(Tilemap3DTransformState next)
    {
        bool changed =
            _orientation != next.Orientation || _floorAxis != next.FloorAxis || _floorLevel != next.FloorLevel;
        _orientation = next.Orientation;
        _floorAxis = next.FloorAxis;
        _floorLevel = next.FloorLevel;
        if (changed)
            Changed?.Invoke();
        return changed;
    }

    private sealed class Adapter : ITilemapBrushTransformAdapter
    {
        public object ToWire()
        {
            var current = Current;
            return new Dictionary<string, object?>(StringComparer.Ordinal)
            {
                ["orientation"] = current._orientation.Index,
                ["floorAxis"] = (int)current._floorAxis,
                ["floorLevel"] = current._floorLevel,
            };
        }

        public object Parse(IReadOnlyDictionary<string, EditorHostWireValue> fields)
        {
            int rotation = checked((int)fields["orientation"].AsI64());
            int axis = checked((int)fields["floorAxis"].AsI64());
            int level = checked((int)fields["floorLevel"].AsI64());
            var orientation = new CellOrientation(rotation);
            var floorAxis = (CellAxis)axis;
            if (axis < 0 || axis > byte.MaxValue || !EnumGuards.IsDefined(floorAxis))
                throw new ArgumentOutOfRangeException(nameof(fields), "Invalid tilemap floor axis.");
            return new Tilemap3DTransformState(orientation, floorAxis, level);
        }

        public bool ApplyParsed(object parsed) => Current.ApplySilent((Tilemap3DTransformState)parsed);
    }
}
