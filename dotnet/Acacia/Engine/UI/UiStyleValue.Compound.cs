using System.Text;

namespace Acacia.Engine.UI;

public readonly partial struct UiStyleValue
{
    private delegate void RecordWriter<T>(T value, Span<byte> destination);

    public static UiStyleValue Angle(float radians) => Scalar(UiStyleValueKind.Angle, radians);
    public static UiStyleValue Duration(float seconds) => Scalar(UiStyleValueKind.Duration, seconds);

    private static UiStyleValue Scalar(UiStyleValueKind kind, float value)
    {
        byte[] payload = new byte[4];
        UiStyleWire.Float(payload, value);
        return new(kind, payload);
    }

    public static UiStyleValue Tracks(ReadOnlySpan<UiTrack> tracks) =>
        List(UiStyleValueKind.TrackList, tracks, 32, static (value, bytes) => value.WriteTo(bytes));

    public static UiStyleValue Transforms(ReadOnlySpan<UiTransformOp> operations) =>
        List(UiStyleValueKind.TransformList, operations, 20, static (value, bytes) => value.WriteTo(bytes));

    public static UiStyleValue Filters(ReadOnlySpan<UiFilterItem> items) =>
        List(UiStyleValueKind.FilterList, items, 12, static (value, bytes) => value.WriteTo(bytes));

    public static UiStyleValue Shadows(ReadOnlySpan<UiShadow> shadows) =>
        List(UiStyleValueKind.ShadowList, shadows, 52, static (value, bytes) => value.WriteTo(bytes));

    public static UiStyleValue TimingFunctions(ReadOnlySpan<UiTimingFunction> functions) =>
        List(UiStyleValueKind.TimingFunctionList, functions, 20, static (value, bytes) => value.WriteTo(bytes));

    public static UiStyleValue Properties(ReadOnlySpan<UiPropertyId> properties) =>
        List(UiStyleValueKind.PropertyIdList, properties, 4, static (value, bytes) =>
        {
            EnumGuards.ThrowIfUndefined(value, nameof(properties));
            UiStyleWire.UInt(bytes, (uint)value);
        });

    public static UiStyleValue AnimationNames(ReadOnlySpan<string?> names)
    {
        CheckCount(names.Length);
        byte[][] encoded = new byte[names.Length][];
        int size = checked(names.Length * 8);
        for (int i = 0; i < names.Length; i++)
        {
            encoded[i] = Encoding.UTF8.GetBytes(names[i] ?? string.Empty);
            size = checked(size + encoded[i].Length);
        }
        byte[] arena = new byte[size];
        int offset = names.Length * 8;
        for (int i = 0; i < names.Length; i++)
        {
            if (encoded[i].Length == 0)
                continue;
            Reference(arena.AsSpan(i * 8), offset, encoded[i].Length);
            encoded[i].CopyTo(arena.AsSpan(offset));
            offset += encoded[i].Length;
        }
        byte[] payload = new byte[8];
        Reference(payload, 0, names.Length);
        return new(UiStyleValueKind.AnimationNameList, payload, arena);
    }

    private static UiStyleValue List<T>(UiStyleValueKind kind, ReadOnlySpan<T> values,
        int recordSize, RecordWriter<T> write)
    {
        byte[] arena = EncodeList(values, recordSize, write);
        byte[] payload = new byte[8];
        Reference(payload, 0, values.Length);
        return new(kind, payload, arena);
    }

    private static byte[] EncodeList<T>(ReadOnlySpan<T> values, int recordSize, RecordWriter<T> write)
    {
        CheckCount(values.Length);
        byte[] arena = new byte[checked(values.Length * recordSize)];
        for (int i = 0; i < values.Length; i++)
            write(values[i], arena.AsSpan(i * recordSize, recordSize));
        return arena;
    }

    private static void CheckCount(int count)
    {
        if (count > UiStyleWire.MaxListCount)
            throw new ArgumentOutOfRangeException(nameof(count), "Style list exceeds the ABI limit.");
    }

    private static void Reference(Span<byte> bytes, int offset, int count)
    {
        UiStyleWire.UInt(bytes, count == 0 ? 0 : checked((uint)offset));
        UiStyleWire.UInt(bytes[4..], checked((uint)count));
    }
}
