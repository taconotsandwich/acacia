using System.ComponentModel;
using System.Globalization;
using System.Text;

namespace Acacia.Engine.Serialization;

/// <summary>Strict conversions from decoded binary data values to generated asset fields.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public static class DataValueReader
{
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
    /// Reads an enum field from its integer value, a member name as declared, or that
    /// name in snake_case, which is how native settings files spell it
    /// (<c>OnDemand</c> is also <c>on_demand</c>).
    /// </summary>
    public static TEnum ToEnum<TEnum>(object value) where TEnum : struct, Enum
    {
        switch (value)
        {
            case long number:
                Type underlying = Enum.GetUnderlyingType(typeof(TEnum));
                return (TEnum)Enum.ToObject(
                    typeof(TEnum), Convert.ChangeType(number, underlying, CultureInfo.InvariantCulture));
            case string name when EnumNames<TEnum>.Members.TryGetValue(name, out TEnum member):
                return member;
            case string name:
                throw new FormatException($"'{name}' is not a {typeof(TEnum).Name} member.");
            default:
                throw new FormatException($"{typeof(TEnum).Name} expects an integer or a member name.");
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

    private static class EnumNames<TEnum> where TEnum : struct, Enum
    {
        internal static readonly Dictionary<string, TEnum> Members = Build();

        private static Dictionary<string, TEnum> Build()
        {
            string[] declared = Enum.GetNames<TEnum>();
            var members = new Dictionary<string, TEnum>(declared.Length * 2, StringComparer.Ordinal);
            foreach (string name in declared)
                members[name] = Enum.Parse<TEnum>(name);
            foreach (string name in declared)
                members.TryAdd(SnakeCase(name), members[name]);
            return members;
        }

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
            double number => checked((float)number),
            _ => throw new FormatException($"Array item {label} must be numeric."),
        };
        RuntimeReferenceGuards.RequireFinite(result, label);
        return result;
    }
}
