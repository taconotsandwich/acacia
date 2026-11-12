using System.Collections.Concurrent;
using System.ComponentModel;
using System.Globalization;
using System.Text;

namespace Acacia.Engine.Serialization;

/// <summary>Strict conversions from decoded binary data values to generated asset fields.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public static partial class DataValueReader
{
    // The strict scalar readers generated data-asset code calls. An integer field takes
    // only an integer in range: no text, no fractions. A float field takes an integer or
    // a number and must stay finite. A bool takes only a bool, a string only a string.

    public static int ToInt32(object value) =>
        (int)IntegerInRange(value, int.MinValue, int.MaxValue, "Int32");

    public static long ToInt64(object value) =>
        value is long number ? number : throw Expected("an integer", value);

    public static byte ToByte(object value) =>
        (byte)IntegerInRange(value, byte.MinValue, byte.MaxValue, "Byte");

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

    public static bool ToBoolean(object value) =>
        value is bool flag ? flag : throw Expected("true or false", value);

    public static string ToString(object value) =>
        value as string ?? throw Expected("a string", value);

    /// <summary>
    /// An asset reference is an asset id. The empty string is the editor's unset form and
    /// reads as the empty ref; any other text that is not an asset id is an error.
    /// </summary>
    public static AssetRef<TAsset> ToAssetRef<TAsset>(object value) where TAsset : Asset =>
        value switch
        {
            "" => AssetRef<TAsset>.Empty,
            string text when AssetRef<TAsset>.TryParse(text, out AssetRef<TAsset> asset) => asset,
            _ => throw Expected("an asset id", value),
        };

    public static System.Numerics.Vector2 ToVector2(object value)
    {
        var list = RequireArray(value, 2, nameof(ToVector2));
        var result = new System.Numerics.Vector2(
            ToFiniteSingle(list[0], "x"),
            ToFiniteSingle(list[1], "y"));
        RuntimeReferenceGuards.RequireFinite(result, nameof(ToVector2));
        return result;
    }

    public static System.Numerics.Vector3 ToVector3(object value)
    {
        var list = RequireArray(value, 3, nameof(ToVector3));
        var result = new System.Numerics.Vector3(
            ToFiniteSingle(list[0], "x"),
            ToFiniteSingle(list[1], "y"),
            ToFiniteSingle(list[2], "z"));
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
            ToFiniteSingle(list[3], "w"));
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
            ToFiniteSingle(list[3], "w"));
        return NormalizeRotation(result, nameof(ToQuaternion));
    }

    /// <summary>
    /// Normalises an authored rotation as the acaciadata importer does. A zero quaternion,
    /// or one whose squared length is not finite, holds no rotation and is an error; the
    /// bound is Rust's <c>f32::EPSILON</c>, which the importer uses.
    /// </summary>
    internal static System.Numerics.Quaternion NormalizeRotation(System.Numerics.Quaternion value, string name)
    {
        float lengthSquared = value.LengthSquared();
        if (!float.IsFinite(lengthSquared) || lengthSquared <= 1.1920929E-07f)
            throw new FormatException($"'{name}' must be a non-zero quaternion with a finite length.");
        return System.Numerics.Quaternion.Normalize(value);
    }

    public static long[] ToLongArray(object value)
    {
        var list = RequireArray(value, expectedCount: null, nameof(ToLongArray));
        var result = new long[list.Count];
        for (int i = 0; i < list.Count; i++)
            result[i] = ToInt64Strict(list[i], i.ToString(CultureInfo.InvariantCulture));
        return result;
    }

    public static int[] ToIntArray(object value)
    {
        var list = RequireArray(value, expectedCount: null, nameof(ToIntArray));
        var result = new int[list.Count];
        for (int i = 0; i < list.Count; i++)
            result[i] = checked((int)ToInt64Strict(list[i], i.ToString(CultureInfo.InvariantCulture)));
        return result;
    }

    public static float[] ToFloatArray(object value)
    {
        var list = RequireArray(value, expectedCount: null, nameof(ToFloatArray));
        var result = new float[list.Count];
        for (int i = 0; i < list.Count; i++)
            result[i] = ToFiniteSingle(list[i], i.ToString(CultureInfo.InvariantCulture));
        return result;
    }

    public static string[] ToStringArray(object value)
    {
        var list = RequireArray(value, expectedCount: null, nameof(ToStringArray));
        var result = new string[list.Count];
        for (int i = 0; i < list.Count; i++)
        {
            if (list[i] is not string text)
                throw new FormatException($"Array item {i} must be a string.");
            result[i] = text;
        }
        return result;
    }

    /// <summary>
    /// Reads an enum from a member name as declared, that name in snake_case
    /// (<c>OnDemand</c> is also <c>on_demand</c>), or the integer value of a declared
    /// member. Anything else, numeric text included, is an error. The editor inspector,
    /// the native editor host and the Rust acaciadata importer read enums by the same rule.
    /// </summary>
    public static TEnum ToEnum<TEnum>(object value) where TEnum : struct, Enum =>
        (TEnum)ToEnum(typeof(TEnum), value, field: null);

    internal static TEnum ParseEnum<TEnum>(string text, string field) where TEnum : struct, Enum =>
        (TEnum)ToEnum(typeof(TEnum), text, field);

    /// <summary>The enum rule for a type known only at run time; <paramref name="field"/> names the value in errors.</summary>
    internal static object ToEnum(Type enumType, object value, string? field)
    {
        EnumMembers members = EnumMembers.For(enumType);
        return value switch
        {
            string name when members.ByName.TryGetValue(name, out object? member) => member,
            string name => throw new FormatException(
                $"{FieldPrefix(field)}'{name}' is not a {enumType.Name} member."),
            long number when members.ByValue.TryGetValue(number, out object? member) => member,
            long number => throw new FormatException(
                $"{FieldPrefix(field)}{number.ToString(CultureInfo.InvariantCulture)} is not a declared {enumType.Name} value."),
            _ => throw new FormatException(
                $"{FieldPrefix(field)}{enumType.Name} expects a member name, its snake_case form, or a declared integer value; found {Describe(value)}."),
        };
    }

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
        private static string SnakeCase(string name)
        {
            var snake = new StringBuilder(name.Length + 4);
            for (int i = 0; i < name.Length; i++)
            {
                if (i > 0 && char.IsUpper(name[i]))
                    snake.Append('_');
                snake.Append(char.ToLowerInvariant(name[i]));
            }
            return snake.ToString();
        }
    }

    public static Dictionary<string, object> ToTable(object value, string name)
    {
        if (value is Dictionary<string, object> table)
            return table;
        throw new FormatException($"Field '{name}' expected a table.");
    }

    public static List<Dictionary<string, object>> ToTableArray(object value, string name)
    {
        if (value is not List<object> list)
            throw new FormatException($"Field '{name}' expected an array of tables.");

        var result = new List<Dictionary<string, object>>(list.Count);
        for (int i = 0; i < list.Count; i++)
        {
            if (list[i] is not Dictionary<string, object> table)
                throw new FormatException($"Field '{name}' element {i} must be a table.");
            result.Add(table);
        }
        return result;
    }

    public static void RequireKnownTableKeys(
        Dictionary<string, object> table, string typeName, params string[] known)
    {
        foreach (var key in table.Keys)
        {
            if (Array.IndexOf(known, key) < 0)
                throw new FormatException($"Unknown field '{key}' in data table for '{typeName}'.");
        }
    }

    private static long IntegerInRange(object value, long least, long most, string type)
    {
        long number = ToInt64(value);
        return number >= least && number <= most
            ? number
            : throw Expected(
                $"an integer in {type} range ({least.ToString(CultureInfo.InvariantCulture)} to {most.ToString(CultureInfo.InvariantCulture)})",
                value);
    }

    private static FormatException Expected(string expected, object? value) =>
        new($"Expected {expected}, found {Describe(value)}.");

    /// <summary>Shows a decoded value with its kind, for error messages.</summary>
    private static string Describe(object? value) => value switch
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

    private static long ToInt64Strict(object value, string label)
    {
        if (value is long number)
            return number;
        throw new FormatException($"Array item {label} must be an integer.");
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
}
