using System.ComponentModel;
using System.Globalization;

namespace Acacia.Engine;

/// <summary>
/// Minimal TOML parser for the flat key=value subset used by .acaciadata files.
/// </summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public static class TomlReader
{
    /// <summary>Parses a flat TOML string into a type name and field dictionary.</summary>
    public static (string typeName, Dictionary<string, object> fields) Parse(string toml)
    {
        var fields = new Dictionary<string, object>();
        string? typeName = null;

        foreach (var rawLine in toml.Split('\n'))
        {
            var line = rawLine.Trim();
            if (line.Length == 0 || line[0] == '#')
                continue;

            var eqIndex = line.IndexOf('=');
            if (eqIndex < 0)
                throw new FormatException($"Malformed TOML line (missing '='): {line}");

            var key = line[..eqIndex].Trim();
            var value = line[(eqIndex + 1)..].Trim();

            if (key == "type")
            {
                typeName = ParseString(value);
                continue;
            }

            fields[key] = ParseValue(value);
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
                return sb.ToString();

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
                return d;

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

        foreach (var element in inner.Split(','))
        {
            var trimmed = element.Trim();
            if (trimmed.Length > 0)
                items.Add(ParseValue(trimmed));
        }

        return items;
    }

    /// <summary>Converts a parsed TOML array to a <see cref="System.Numerics.Vector2"/>.</summary>
    public static System.Numerics.Vector2 ToVector2(object value)
    {
        var list = (List<object>)value;
        return new System.Numerics.Vector2(
            Convert.ToSingle(list[0]),
            Convert.ToSingle(list[1]));
    }

    /// <summary>Converts a parsed TOML array to a <see cref="System.Numerics.Vector3"/>.</summary>
    public static System.Numerics.Vector3 ToVector3(object value)
    {
        var list = (List<object>)value;
        return new System.Numerics.Vector3(
            Convert.ToSingle(list[0]),
            Convert.ToSingle(list[1]),
            Convert.ToSingle(list[2]));
    }

    /// <summary>Converts a parsed TOML array to a <see cref="System.Numerics.Vector4"/>.</summary>
    public static System.Numerics.Vector4 ToVector4(object value)
    {
        var list = (List<object>)value;
        return new System.Numerics.Vector4(
            Convert.ToSingle(list[0]),
            Convert.ToSingle(list[1]),
            Convert.ToSingle(list[2]),
            Convert.ToSingle(list[3]));
    }

    /// <summary>Converts a parsed TOML array to a <see cref="System.Numerics.Quaternion"/>.</summary>
    public static System.Numerics.Quaternion ToQuaternion(object value)
    {
        var list = (List<object>)value;
        return new System.Numerics.Quaternion(
            Convert.ToSingle(list[0]),
            Convert.ToSingle(list[1]),
            Convert.ToSingle(list[2]),
            Convert.ToSingle(list[3]));
    }

    /// <summary>Converts a parsed TOML array to a <c>long[]</c>.</summary>
    public static long[] ToLongArray(object value)
    {
        var list = (List<object>)value;
        var result = new long[list.Count];
        for (int i = 0; i < list.Count; i++)
            result[i] = Convert.ToInt64(list[i]);
        return result;
    }

    /// <summary>Converts a parsed TOML array to an <c>int[]</c>.</summary>
    public static int[] ToIntArray(object value)
    {
        var list = (List<object>)value;
        var result = new int[list.Count];
        for (int i = 0; i < list.Count; i++)
            result[i] = Convert.ToInt32(list[i]);
        return result;
    }

    /// <summary>Converts a parsed TOML array to a <c>float[]</c>.</summary>
    public static float[] ToFloatArray(object value)
    {
        var list = (List<object>)value;
        var result = new float[list.Count];
        for (int i = 0; i < list.Count; i++)
            result[i] = Convert.ToSingle(list[i]);
        return result;
    }

    /// <summary>Converts a parsed TOML array to a <c>string[]</c>.</summary>
    public static string[] ToStringArray(object value)
    {
        var list = (List<object>)value;
        var result = new string[list.Count];
        for (int i = 0; i < list.Count; i++)
            result[i] = Convert.ToString(list[i]) ?? "";
        return result;
    }
}
