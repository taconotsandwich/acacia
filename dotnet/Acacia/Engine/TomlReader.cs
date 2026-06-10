using System.ComponentModel;
using System.Globalization;

namespace Acacia.Engine;

/// <summary>
/// Minimal TOML parser for the flat key=value subset used by .acaciadata files.
/// </summary>
/// <remarks>
/// Only root-level <c>key = value</c> pairs are read. A TOML table header (<c>[table]</c> or
/// <c>[[array]]</c>) marks the end of the flat subset: in TOML all root-level keys precede the
/// first table header, so parsing stops there and the table sections are ignored. Asset types
/// whose schema includes nested tables (for example <c>InputActionMapAsset</c>) carry their full
/// structure to the native loader, which parses the raw TOML itself; the managed side only needs
/// the top-level <c>type</c> (and any flat fields) to construct and cache the instance.
/// </remarks>
[EditorBrowsable(EditorBrowsableState.Never)]
public static class TomlReader
{
    /// <summary>Parses the flat (root-level) portion of a TOML string into a type name and field dictionary.</summary>
    public static (string typeName, Dictionary<string, object> fields) Parse(string toml)
    {
        ArgumentNullException.ThrowIfNull(toml);

        var fields = new Dictionary<string, object>(StringComparer.Ordinal);
        string? typeName = null;

        foreach (var rawLine in toml.Split('\n'))
        {
            var line = rawLine.Trim();
            if (line.Length == 0 || line[0] == '#')
                continue;

            // A table header ([table] / [[array]]) ends the flat root section. Everything below it
            // belongs to tables, which this flat reader does not model; the consuming asset type
            // (e.g. an input action map, parsed natively) handles that structure from the raw TOML.
            if (line[0] == '[')
                break;

            var eqIndex = line.IndexOf('=');
            if (eqIndex < 0)
                throw new FormatException($"Malformed TOML line (missing '='): {line}");

            var key = line[..eqIndex].Trim();
            var value = line[(eqIndex + 1)..].Trim();
            RequireKey(key);

            if (key == "type")
            {
                if (typeName is not null)
                    throw new FormatException("TOML contains duplicate 'type' keys.");
                typeName = ParseString(value);
                RuntimeReferenceGuards.RequireName(typeName, nameof(typeName));
                continue;
            }

            if (!fields.TryAdd(key, ParseValue(value)))
                throw new FormatException($"TOML contains duplicate key '{key}'.");
        }

        if (typeName == null)
            throw new FormatException("TOML is missing required 'type' key.");

        return (typeName, fields);
    }

    private static object ParseValue(string value)
    {
        if (value.Length == 0)
            throw new FormatException("Empty value.");

        if (value[0] == '"')
            return ParseString(value);

        if (value == "true")
            return true;

        if (value == "false")
            return false;

        if (value[0] == '[')
            return ParseArray(value);

        return ParseNumber(value);
    }

    private static string ParseString(string value)
    {
        if (value.Length < 2 || value[0] != '"')
            throw new FormatException($"Expected quoted string: {value}");

        var sb = new System.Text.StringBuilder();
        var i = 1;
        while (i < value.Length)
        {
            var ch = value[i];
            if (ch == '"')
            {
                if (value[(i + 1)..].Trim().Length != 0)
                    throw new FormatException($"Unexpected characters after string: {value}");
                return sb.ToString();
            }

            if (ch == '\\')
            {
                i++;
                if (i >= value.Length)
                    throw new FormatException("Unterminated escape sequence.");

                sb.Append(value[i] switch
                {
                    'n' => '\n',
                    't' => '\t',
                    '\\' => '\\',
                    '"' => '"',
                    _ => throw new FormatException($"Unknown escape: \\{value[i]}")
                });
            }
            else
            {
                sb.Append(ch);
            }

            i++;
        }

        throw new FormatException($"Unterminated string: {value}");
    }

    private static object ParseNumber(string value)
    {
        if (value.Contains('.') || value.Contains('e') || value.Contains('E'))
        {
            if (double.TryParse(value, NumberStyles.Float, CultureInfo.InvariantCulture, out var d))
            {
                if (!double.IsFinite(d))
                    throw new FormatException($"Invalid non-finite float: {value}");
                return d;
            }

            throw new FormatException($"Invalid float: {value}");
        }

        if (long.TryParse(value, NumberStyles.Integer, CultureInfo.InvariantCulture, out var l))
            return l;

        throw new FormatException($"Invalid integer: {value}");
    }

    private static List<object> ParseArray(string value)
    {
        if (value.Length < 2 || value[0] != '[' || value[^1] != ']')
            throw new FormatException($"Malformed array: {value}");

        var inner = value[1..^1].Trim();
        var items = new List<object>();

        if (inner.Length == 0)
            return items;

        foreach (var element in SplitArrayElements(inner))
        {
            var trimmed = element.Trim();
            if (trimmed.Length == 0)
                throw new FormatException($"Malformed array element in: {value}");
            items.Add(ParseValue(trimmed));
        }

        return items;
    }

    /// <summary>Converts a parsed TOML array to a <see cref="System.Numerics.Vector2"/>.</summary>
    public static System.Numerics.Vector2 ToVector2(object value)
    {
        var list = RequireArray(value, 2, nameof(ToVector2));
        var result = new System.Numerics.Vector2(
            ToFiniteSingle(list[0], "x"),
            ToFiniteSingle(list[1], "y"));
        RuntimeReferenceGuards.RequireFinite(result, nameof(ToVector2));
        return result;
    }

    /// <summary>Converts a parsed TOML array to a <see cref="System.Numerics.Vector3"/>.</summary>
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

    /// <summary>Converts a parsed TOML array to a <see cref="System.Numerics.Vector4"/>.</summary>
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

    /// <summary>Converts a parsed TOML array to a <see cref="System.Numerics.Quaternion"/>.</summary>
    public static System.Numerics.Quaternion ToQuaternion(object value)
    {
        var list = RequireArray(value, 4, nameof(ToQuaternion));
        var result = new System.Numerics.Quaternion(
            ToFiniteSingle(list[0], "x"),
            ToFiniteSingle(list[1], "y"),
            ToFiniteSingle(list[2], "z"),
            ToFiniteSingle(list[3], "w"));
        RuntimeReferenceGuards.RequireFinite(result, nameof(ToQuaternion));
        return result;
    }

    /// <summary>Converts a parsed TOML array to a <c>long[]</c>.</summary>
    public static long[] ToLongArray(object value)
    {
        var list = RequireArray(value, expectedCount: null, nameof(ToLongArray));
        var result = new long[list.Count];
        for (int i = 0; i < list.Count; i++)
            result[i] = ToInt64Strict(list[i], i.ToString(CultureInfo.InvariantCulture));
        return result;
    }

    /// <summary>Converts a parsed TOML array to an <c>int[]</c>.</summary>
    public static int[] ToIntArray(object value)
    {
        var list = RequireArray(value, expectedCount: null, nameof(ToIntArray));
        var result = new int[list.Count];
        for (int i = 0; i < list.Count; i++)
            result[i] = checked((int)ToInt64Strict(list[i], i.ToString(CultureInfo.InvariantCulture)));
        return result;
    }

    /// <summary>Converts a parsed TOML array to a <c>float[]</c>.</summary>
    public static float[] ToFloatArray(object value)
    {
        var list = RequireArray(value, expectedCount: null, nameof(ToFloatArray));
        var result = new float[list.Count];
        for (int i = 0; i < list.Count; i++)
            result[i] = ToFiniteSingle(list[i], i.ToString(CultureInfo.InvariantCulture));
        return result;
    }

    /// <summary>Converts a parsed TOML array to a <c>string[]</c>.</summary>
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

    private static void RequireKey(string key)
    {
        RuntimeReferenceGuards.RequireName(key, nameof(key));
        if (key.AsSpan().IndexOfAny('\0', '/', '\\') >= 0)
            throw new FormatException($"Invalid TOML key: {key}");
    }

    private static IEnumerable<string> SplitArrayElements(string inner)
    {
        int start = 0;
        bool inString = false;
        bool escaped = false;
        for (int i = 0; i < inner.Length; i++)
        {
            char ch = inner[i];
            if (inString)
            {
                if (escaped)
                {
                    escaped = false;
                    continue;
                }
                if (ch == '\\')
                {
                    escaped = true;
                    continue;
                }
                if (ch == '"')
                    inString = false;
                continue;
            }

            if (ch == '"')
            {
                inString = true;
                continue;
            }
            if (ch != ',')
                continue;

            yield return inner[start..i];
            start = i + 1;
        }

        if (inString)
            throw new FormatException($"Unterminated string in array: {inner}");
        yield return inner[start..];
    }

    private static List<object> RequireArray(object value, int? expectedCount, string name)
    {
        if (value is not List<object> list)
            throw new FormatException($"{name} expected a TOML array.");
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
