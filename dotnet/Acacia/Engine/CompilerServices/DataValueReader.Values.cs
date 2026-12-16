using System.Globalization;
using System.Numerics;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.CompilerServices;

public static partial class DataValueReader
{
    // The rest of the tree field types, by the same strict rules: integers in range, finite
    // numbers, exact array lengths. A value an engine type's constructor rejects (a colour
    // channel outside 0..1, a negative rectangle size) is a format error too.

    public static sbyte ToSByte(object value) => (sbyte)IntegerInRange(value, sbyte.MinValue, sbyte.MaxValue, "SByte");

    public static short ToInt16(object value) => (short)IntegerInRange(value, short.MinValue, short.MaxValue, "Int16");

    public static ushort ToUInt16(object value) =>
        (ushort)IntegerInRange(value, ushort.MinValue, ushort.MaxValue, "UInt16");

    public static uint ToUInt32(object value) => (uint)IntegerInRange(value, uint.MinValue, uint.MaxValue, "UInt32");

    /// <summary>A ulong is stored as the bit pattern of an i64, so every integer reads.</summary>
    public static ulong ToUInt64(object value) => unchecked((ulong)ToInt64(value));

    public static char ToChar(object value) =>
        value is string { Length: 1 } text && !char.IsSurrogate(text[0])
            ? text[0]
            : throw Expected("a single character", value);

    /// <summary>A GUID in its 36-character "D" form.</summary>
    public static Guid ToGuid(object value) =>
        value is string text && Guid.TryParseExact(text, "D", out Guid guid)
            ? guid
            : throw Expected("a GUID in xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx form", value);

    /// <summary>An entity handle is its raw 64 bits, meaningful only within the world that wrote it.</summary>
    public static EntityRef ToEntityRef(object value) => new(new Entity { Bits = unchecked((ulong)ToInt64(value)) });

    /// <summary>16 numbers, row by row.</summary>
    public static Matrix4x4 ToMatrix4x4(object value)
    {
        List<object> list = RequireArray(value, 16, nameof(ToMatrix4x4));
        Span<float> m = stackalloc float[16];
        for (int i = 0; i < 16; i++)
            m[i] = ToFiniteSingle(list[i], i.ToString(CultureInfo.InvariantCulture));
        return new Matrix4x4(
            m[0],
            m[1],
            m[2],
            m[3],
            m[4],
            m[5],
            m[6],
            m[7],
            m[8],
            m[9],
            m[10],
            m[11],
            m[12],
            m[13],
            m[14],
            m[15]
        );
    }

    /// <summary><c>[r, g, b]</c> or <c>[r, g, b, a]</c>, each in 0..1; alpha defaults to 1.</summary>
    public static Color ToColor(object value)
    {
        List<object> list = RequireArray(value, 3, 4, nameof(ToColor));
        float r = ToFiniteSingle(list[0], "r");
        float g = ToFiniteSingle(list[1], "g");
        float b = ToFiniteSingle(list[2], "b");
        float a = list.Count == 4 ? ToFiniteSingle(list[3], "a") : 1f;
        try
        {
            return new Color(r, g, b, a);
        }
        catch (ArgumentOutOfRangeException error)
        {
            throw new FormatException($"{nameof(ToColor)}: {error.Message}", error);
        }
    }

    /// <summary><c>[r, g, b]</c> or <c>[r, g, b, a]</c>, each 0..255; alpha defaults to 255.</summary>
    public static Color32 ToColor32(object value)
    {
        List<object> list = RequireArray(value, 3, 4, nameof(ToColor32));
        return new Color32(
            ByteItem(list[0], "r"),
            ByteItem(list[1], "g"),
            ByteItem(list[2], "b"),
            list.Count == 4 ? ByteItem(list[3], "a") : byte.MaxValue
        );
    }

    /// <summary><c>[x, y, width, height]</c>.</summary>
    public static Rect ToRect(object value)
    {
        List<object> list = RequireArray(value, 4, nameof(ToRect));
        return new Rect(
            ToFiniteSingle(list[0], "x"),
            ToFiniteSingle(list[1], "y"),
            ToFiniteSingle(list[2], "width"),
            ToFiniteSingle(list[3], "height")
        );
    }

    /// <summary><c>[x, y, width, height]</c>, the size not negative.</summary>
    public static RectInt ToRectInt(object value)
    {
        List<object> list = RequireArray(value, 4, nameof(ToRectInt));
        var position = new Vector2Int(Int32Item(list[0], "x"), Int32Item(list[1], "y"));
        var size = new Vector2Int(Int32Item(list[2], "width"), Int32Item(list[3], "height"));
        try
        {
            return new RectInt(position, size);
        }
        catch (ArgumentOutOfRangeException error)
        {
            throw new FormatException($"{nameof(ToRectInt)}: {error.Message}", error);
        }
    }

    /// <summary><c>[start, length]</c>.</summary>
    public static RangeInt ToRangeInt(object value)
    {
        List<object> list = RequireArray(value, 2, nameof(ToRangeInt));
        return new RangeInt(Int32Item(list[0], "start"), Int32Item(list[1], "length"));
    }

    public static Vector2Int ToVector2Int(object value)
    {
        List<object> list = RequireArray(value, 2, nameof(ToVector2Int));
        return new Vector2Int(Int32Item(list[0], "x"), Int32Item(list[1], "y"));
    }

    public static Vector3Int ToVector3Int(object value)
    {
        List<object> list = RequireArray(value, 3, nameof(ToVector3Int));
        return new Vector3Int(Int32Item(list[0], "x"), Int32Item(list[1], "y"), Int32Item(list[2], "z"));
    }

    /// <summary>
    /// The name an enum value is stored by: its declared member name. A value no member
    /// declares (a cast integer, a <c>[Flags]</c> combination) cannot be read back by
    /// <see cref="ToEnum{TEnum}"/>, so it is an error here.
    /// </summary>
    public static string EnumName<TEnum>(TEnum value)
        where TEnum : struct, Enum => Enum.GetName(value) ?? throw Undeclared(typeof(TEnum), value);

    /// <summary>
    /// The enum write rule for a type known only at run time; <paramref name="field"/> names the value in errors.
    /// </summary>
    internal static string EnumName(Type enumType, object value, string? field) =>
        Enum.GetName(enumType, value) ?? throw Undeclared(enumType, value, field);

    private static FormatException Undeclared(Type enumType, object value, string? field = null) =>
        new(
            $"{FieldPrefix(field)}{Convert.ToString(value, CultureInfo.InvariantCulture)} is not a declared "
                + $"{enumType.Name} member, so it cannot be stored."
        );

    private static List<object> RequireArray(object value, int least, int most, string name)
    {
        if (value is not List<object> list)
            throw new FormatException($"{name} expected an array.");
        if (list.Count < least || list.Count > most)
            throw new FormatException($"{name} expected {least} or {most} elements, got {list.Count}.");
        return list;
    }

    private static int Int32Item(object value, string label) =>
        value is long number && number >= int.MinValue && number <= int.MaxValue
            ? (int)number
            : throw new FormatException($"Array item {label} must be an integer in Int32 range.");

    private static byte ByteItem(object value, string label) =>
        value is long number && number >= byte.MinValue && number <= byte.MaxValue
            ? (byte)number
            : throw new FormatException($"Array item {label} must be an integer from 0 to 255.");
}
