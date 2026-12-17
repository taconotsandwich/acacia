using System.Collections.Concurrent;
using System.ComponentModel;
using System.Globalization;
using System.Numerics;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Serialization;
using Acacia.Shared;

namespace Acacia.Engine.CompilerServices;

/// <summary>Strict conversions from decoded binary data values to generated asset fields.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public static partial class DataValueReader
{
    // The strict scalar readers generated data-asset code calls. An integer field takes
    // only an integer in range: no text, no fractions. A float field takes an integer or
    // a number and must stay finite. A bool takes only a bool, a string only a string.

    public static int ToInt32(object value) => (int)IntegerInRange(value, int.MinValue, int.MaxValue, "Int32");

    public static long ToInt64(object value) => value is long number ? number : throw Expected("an integer", value);

    public static byte ToByte(object value) => (byte)IntegerInRange(value, byte.MinValue, byte.MaxValue, "Byte");

    public static float ToSingle(object value)
    {
        float number = (float)ToDouble(value);
        return float.IsFinite(number) ? number : throw Expected("a number in Single range", value);
    }

    public static double ToDouble(object value)
    {
        double number = value switch
        {
            long integer => integer,
            double real => real,
            _ => throw Expected("a number", value),
        };
        return double.IsFinite(number) ? number : throw Expected("a finite number", value);
    }

    public static bool ToBoolean(object value) => value is bool flag ? flag : throw Expected("true or false", value);

    public static string ToString(object value) => value as string ?? throw Expected("a string", value);

    /// <summary>
    /// An asset reference is an asset id. The empty string is the editor's unset form and
    /// reads as the empty ref; any other text that is not an asset id is an error.
    /// </summary>
    public static AssetRef<TAsset> ToAssetRef<TAsset>(object value)
        where TAsset : Asset =>
        value switch
        {
            "" => AssetRef<TAsset>.Empty,
            string text when AssetRef<TAsset>.TryParse(text, out AssetRef<TAsset> asset) => asset,
            _ => throw Expected("an asset id", value),
        };

    public static System.Numerics.Vector2 ToVector2(object value)
    {
        var list = RequireArray(value, 2, nameof(ToVector2));
        var result = new System.Numerics.Vector2(ToFiniteSingle(list[0], "x"), ToFiniteSingle(list[1], "y"));
        RuntimeReferenceGuards.RequireFinite(result, nameof(ToVector2));
        return result;
    }

    public static System.Numerics.Vector3 ToVector3(object value)
    {
        var list = RequireArray(value, 3, nameof(ToVector3));
        var result = new System.Numerics.Vector3(
            ToFiniteSingle(list[0], "x"),
            ToFiniteSingle(list[1], "y"),
            ToFiniteSingle(list[2], "z")
        );
        RuntimeReferenceGuards.RequireFinite(result, nameof(ToVector3));
        return result;
    }

    public static System.Numerics.Vector4 ToVector4(object value)
    {
        var list = RequireArray(value, 4, nameof(ToVector4));
        var result = new System.Numerics.Vector4(
            ToFiniteSingle(list[0], "x"),
            ToFiniteSingle(list[1], "y"),
            ToFiniteSingle(list[2], "z"),
            ToFiniteSingle(list[3], "w")
        );
        RuntimeReferenceGuards.RequireFinite(result, nameof(ToVector4));
        return result;
    }

    public static System.Numerics.Quaternion ToQuaternion(object value)
    {
        var list = RequireArray(value, 4, nameof(ToQuaternion));
        var result = new System.Numerics.Quaternion(
            ToFiniteSingle(list[0], "x"),
            ToFiniteSingle(list[1], "y"),
            ToFiniteSingle(list[2], "z"),
            ToFiniteSingle(list[3], "w")
        );
        return NormalizeRotation(result, nameof(ToQuaternion));
    }

    /// <summary>
    /// Normalises an authored rotation as the acaciadata importer does. A zero quaternion,
    /// or one whose squared length is not finite, holds no rotation and is an error; the
    /// bound is Rust's <c>f32::EPSILON</c>, which the importer uses.
    /// </summary>
    internal static System.Numerics.Quaternion NormalizeRotation(System.Numerics.Quaternion value, string name) =>
        HoldsRotation(value)
            ? System.Numerics.Quaternion.Normalize(value)
            : throw new FormatException($"'{name}' must be a non-zero quaternion with a finite length.");

    /// <summary>Whether <see cref="NormalizeRotation"/> accepts the quaternion.</summary>
    internal static bool HoldsRotation(System.Numerics.Quaternion value)
    {
        float lengthSquared = value.LengthSquared();
        return float.IsFinite(lengthSquared) && lengthSquared > 1.1920929E-07f;
    }

    /// <summary>
    /// Reads an enum from a member name as declared, that name in snake_case
    /// (<c>OnDemand</c> is also <c>on_demand</c>), or the integer value of a declared
    /// member. Anything else, numeric text included, is an error. The editor inspector,
    /// the native editor host and the Rust acaciadata importer read enums by the same rule.
    /// </summary>
    public static TEnum ToEnum<TEnum>(object value)
        where TEnum : struct, Enum => (TEnum)ToEnum(typeof(TEnum), value, field: null);

    internal static TEnum ParseEnum<TEnum>(string text, string field)
        where TEnum : struct, Enum => (TEnum)ToEnum(typeof(TEnum), text, field);

    /// <summary>
    /// <see cref="ParseEnum{TEnum}"/> for callers that word their own error: false unless
    /// <paramref name="text"/> is a member name as declared or in snake_case.
    /// </summary>
    internal static bool TryParseEnum<TEnum>(string text, out TEnum value)
        where TEnum : struct, Enum
    {
        bool found = EnumMembers.For(typeof(TEnum)).ByName.TryGetValue(text, out object? member);
        value = found ? (TEnum)member! : default;
        return found;
    }

    /// <summary>
    /// The enum rule for a type known only at run time; <paramref name="field"/> names the value in errors.
    /// </summary>
    internal static object ToEnum(Type enumType, object value, string? field)
    {
        EnumMembers members = EnumMembers.For(enumType);
        return value switch
        {
            string name when members.ByName.TryGetValue(name, out object? member) => member,
            string name => throw new UnknownEnumNameException(
                $"{FieldPrefix(field)}'{name}' is not a {enumType.Name} member."
            ),
            long number when members.ByValue.TryGetValue(number, out object? member) => member,
            long number => throw new FormatException(
                $"{FieldPrefix(field)}{number.ToString(CultureInfo.InvariantCulture)} is not a declared {enumType.Name}"
                    + " value."
            ),
            _ => throw new FormatException(
                $"{FieldPrefix(field)}{enumType.Name} expects a member name, its snake_case form, or a declared "
                    + $"integer value; found {Describe(value)}."
            ),
        };
    }

    /// <summary>
    /// True when <paramref name="name"/> is a member name of <typeparamref name="TEnum"/> or its snake_case form.
    /// </summary>
    internal static bool IsEnumName<TEnum>(string name)
        where TEnum : struct, Enum => EnumMembers.For(typeof(TEnum)).ByName.ContainsKey(name);

    /// <summary>
    /// True when <paramref name="name"/> spells the member name <paramref name="declared"/>, as declared or in
    /// snake_case.
    /// </summary>
    internal static bool NamesMember(string name, string declared) =>
        name == declared || name == EnumMembers.SnakeCase(declared);

    private static string FieldPrefix(string? field) => field is null ? "" : $"Field '{field}': ";

    /// <summary>The members of one enum type by name, snake_case name and integer value.</summary>
    private sealed class EnumMembers
    {
        private static readonly ConcurrentDictionary<Type, EnumMembers> Cache = new();

        internal readonly Dictionary<string, object> ByName = new(StringComparer.Ordinal);
        internal readonly Dictionary<long, object> ByValue = new();

        private EnumMembers(Type enumType)
        {
            string[] names = Enum.GetNames(enumType);
            Array values = Enum.GetValuesAsUnderlyingType(enumType);
            for (int i = 0; i < names.Length; i++)
            {
                object underlying = values.GetValue(i)!;
                object member = Enum.ToObject(enumType, underlying);
                ByName[names[i]] = member;
                // A value past long.MaxValue cannot be written as an integer, only by name.
                if (underlying is not ulong wide || wide <= long.MaxValue)
                    ByValue.TryAdd(Convert.ToInt64(underlying, CultureInfo.InvariantCulture), member);
            }

            // A declared name wins over another member's snake_case form.
            for (int i = 0; i < names.Length; i++)
                ByName.TryAdd(SnakeCase(names[i]), ByName[names[i]]);
        }

        internal static EnumMembers For(Type enumType) =>
            Cache.GetOrAdd(enumType, static type => new EnumMembers(type));

        /// <summary>
        /// <c>PingPong</c> is <c>ping_pong</c>: an underscore before every upper-case letter
        /// after the first, then lower case; the Rust importer spells it the same way.
        /// </summary>
        internal static string SnakeCase(string name) => AcaciaNaming.ToSnakeCase(name, splitAcronyms: true);
    }

    private static long IntegerInRange(object value, long least, long most, string type)
    {
        long number = ToInt64(value);
        return number >= least && number <= most
            ? number
            : throw Expected(
                $"an integer in {type} range ({least.ToString(CultureInfo.InvariantCulture)} to "
                    + $"{most.ToString(CultureInfo.InvariantCulture)})",
                value
            );
    }

    private static FormatException Expected(string expected, object? value) =>
        new($"Expected {expected}, found {Describe(value)}.");

    /// <summary>Shows a decoded value with its kind, for error messages.</summary>
    private static string Describe(object? value) =>
        value switch
        {
            null => "nothing",
            string text => $"the string '{text}'",
            long number => $"the integer {number.ToString(CultureInfo.InvariantCulture)}",
            double number => $"the number {number.ToString("R", CultureInfo.InvariantCulture)}",
            bool flag => flag ? "true" : "false",
            List<object> => "an array",
            Dictionary<string, object> => "a table",
            _ => Convert.ToString(value, CultureInfo.InvariantCulture) ?? "nothing",
        };

    private static List<object> RequireArray(object value, int? expectedCount, string name)
    {
        if (value is not List<object> list)
            throw new FormatException($"{name} expected an array.");
        if (expectedCount.HasValue && list.Count != expectedCount.Value)
            throw new FormatException($"{name} expected {expectedCount.Value} elements, got {list.Count}.");
        return list;
    }

    private static float ToFiniteSingle(object value, string label)
    {
        float result = value switch
        {
            long integer => integer,
            double number => (float)number,
            _ => throw new FormatException($"Array item {label} must be numeric."),
        };
        return float.IsFinite(result)
            ? result
            : throw new FormatException($"Array item {label} must be a finite number in Single range.");
    }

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
