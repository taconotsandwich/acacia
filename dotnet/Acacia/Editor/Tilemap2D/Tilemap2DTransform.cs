using Acacia.Editor.Tilemap;

namespace Acacia.Editor.Tilemap2D;

public sealed class Tilemap2DTransform
{
    private static readonly Adapter TransformAdapter = new();
    private static readonly Tilemap2DPaletteSection PaletteSection = new();

    public static Tilemap2DTransform Current { get; } = new();
    private bool _flipHorizontal;
    private bool _flipVertical;
    private bool _flipDiagonal;
    private byte _tint;
    public event Action? Changed;

    private Tilemap2DTransform() { }

    public bool FlipHorizontal
    {
        get => _flipHorizontal;
        set => Set(ref _flipHorizontal, value);
    }

    public bool FlipVertical
    {
        get => _flipVertical;
        set => Set(ref _flipVertical, value);
    }

    public bool FlipDiagonal
    {
        get => _flipDiagonal;
        set => Set(ref _flipDiagonal, value);
    }

    public byte Tint
    {
        get => _tint;
        set => Set(ref _tint, value);
    }

    internal Tilemap2DTransformState SnapshotState() => new(_flipHorizontal, _flipVertical, _flipDiagonal, _tint);

    internal void Reset()
    {
        if (ApplySilent(default))
            TilemapBrush.Current.NotifyChanged();
    }

    [OnCodeInitializing]
    internal static void EnsureRegistered()
    {
        TilemapBrush.RegisterTransform("2d", TransformAdapter);
        TilemapPaintToolHost.RegisterSection(PaletteSection);
    }

    [OnCodeDeinitializing]
    private static void Unregister()
    {
        TilemapBrush.UnregisterTransform("2d", TransformAdapter);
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

    private bool ApplySilent(Tilemap2DTransformState next)
    {
        bool changed =
            _flipHorizontal != next.FlipHorizontal
            || _flipVertical != next.FlipVertical
            || _flipDiagonal != next.FlipDiagonal
            || _tint != next.Tint;
        _flipHorizontal = next.FlipHorizontal;
        _flipVertical = next.FlipVertical;
        _flipDiagonal = next.FlipDiagonal;
        _tint = next.Tint;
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
                ["flipHorizontal"] = current._flipHorizontal,
                ["flipVertical"] = current._flipVertical,
                ["flipDiagonal"] = current._flipDiagonal,
                ["tint"] = (int)current._tint,
            };
        }

        public object Parse(IReadOnlyDictionary<string, EditorHostWireValue> fields)
        {
            bool flipHorizontal = fields["flipHorizontal"].AsBool();
            bool flipVertical = fields["flipVertical"].AsBool();
            bool flipDiagonal = fields["flipDiagonal"].AsBool();
            long tint = fields["tint"].AsI64();
            if (tint < 0 || tint > byte.MaxValue)
                throw new ArgumentOutOfRangeException(nameof(fields), "Invalid tilemap tint index.");
            return new Tilemap2DTransformState(flipHorizontal, flipVertical, flipDiagonal, (byte)tint);
        }

        public bool ApplyParsed(object parsed) => Current.ApplySilent((Tilemap2DTransformState)parsed);
    }
}
