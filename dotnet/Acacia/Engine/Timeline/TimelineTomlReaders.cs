using System.Numerics;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Curves;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Timeline;

/// <summary>
/// Helpers for <see cref="TimelineClipBuilder"/> authors. The TOML loader hands plugins a
/// deserialized dictionary view of a clip entry; these readers normalize the
/// long/int/double/float numeric variability that different TOML deserializers can produce
/// without accepting numeric strings.
/// </summary>
/// <remarks>
/// <para>
/// These helpers are not meant to be a general-purpose TOML reading API -- they only cover
/// what timeline clip builders typically need (numeric scalars, strings, bools, fixed-length
/// vector arrays, lists of nested tables). For arbitrary TOML access, walk the dictionary
/// directly.
/// </para>
/// </remarks>
internal static class TimelineTomlReaders
{
    /// <summary>Read a required float; accepts long/int/double/float TOML scalars.</summary>
    public static float ReadFloat(IReadOnlyDictionary<string, object?> entry, string key) =>
        TryReadFloat(entry, key, out float value)
            ? value
            : throw new FormatException($"timeline TOML: missing required key '{key}'");

    /// <summary>Read an optional float; returns <paramref name="defaultValue"/> when absent.</summary>
    public static float ReadFloatOrDefault(
        IReadOnlyDictionary<string, object?> entry,
        string key,
        float defaultValue = 0f
    ) => TryReadFloat(entry, key, out float value) ? value : defaultValue;

    internal static bool TryReadFloat(IReadOnlyDictionary<string, object?> entry, string key, out float value)
    {
        if (entry.TryGetValue(key, out var raw) && raw is not null)
        {
            value = ConvertToFloat(raw, key);
            return true;
        }
        value = 0f;
        return false;
    }

    /// <summary>Read a required string.</summary>
    public static string ReadString(IReadOnlyDictionary<string, object?> entry, string key) =>
        ReadStringOrNull(entry, key)
        ?? throw new FormatException($"timeline TOML: missing required string key '{key}'");

    /// <summary>Read an optional string; returns null when absent and rejects any other value.</summary>
    public static string? ReadStringOrNull(IReadOnlyDictionary<string, object?> entry, string key) =>
        !entry.TryGetValue(key, out var raw)
            ? null
            : raw as string
                ?? throw new FormatException($"timeline TOML: '{key}' must be a string (got {raw?.GetType()})");

    /// <summary>Read an optional bool.</summary>
    public static bool ReadBoolOrDefault(
        IReadOnlyDictionary<string, object?> entry,
        string key,
        bool defaultValue = false
    ) => TryReadBool(entry, key, out bool value) ? value : defaultValue;

    internal static bool TryReadBool(IReadOnlyDictionary<string, object?> entry, string key, out bool value)
    {
        value = false;
        if (!entry.TryGetValue(key, out var raw))
            return false;
        value = raw is bool flag
            ? flag
            : throw new FormatException($"timeline TOML: '{key}' must be a boolean (got {raw?.GetType()})");
        return true;
    }

    /// <summary>Read a required TOML boolean.</summary>
    public static bool ReadBool(IReadOnlyDictionary<string, object?> entry, string key) =>
        RequireKey(entry, key) switch
        {
            bool value => value,
            var raw => throw new FormatException($"timeline TOML: '{key}' must be a boolean (got {raw.GetType()})"),
        };

    /// <summary>Read a required TOML integer within the <see cref="int"/> range.</summary>
    public static int ReadInt32(IReadOnlyDictionary<string, object?> entry, string key) =>
        RequireKey(entry, key) switch
        {
            int value => value,
            long value when value is >= int.MinValue and <= int.MaxValue => (int)value,
            long value => throw new FormatException(
                $"timeline TOML: '{key}' must be within the Int32 range (got {value})"
            ),
            var raw => throw new FormatException($"timeline TOML: '{key}' must be an integer (got {raw.GetType()})"),
        };

    private static object RequireKey(IReadOnlyDictionary<string, object?> entry, string key) =>
        entry.TryGetValue(key, out var raw) && raw is not null
            ? raw
            : throw new FormatException($"timeline TOML: missing required key '{key}'");

    /// <summary>Read a fixed-length 2-element vector array.</summary>
    public static Vector2 ReadVector2(IReadOnlyDictionary<string, object?> entry, string key)
    {
        Span<float> v = stackalloc float[2];
        ReadFloats(entry, key, v);
        return new Vector2(v[0], v[1]);
    }

    /// <summary>Read a fixed-length 3-element vector array.</summary>
    public static Vector3 ReadVector3(IReadOnlyDictionary<string, object?> entry, string key)
    {
        Span<float> v = stackalloc float[3];
        ReadFloats(entry, key, v);
        return new Vector3(v[0], v[1], v[2]);
    }

    /// <summary>Read a fixed-length 4-element vector array.</summary>
    public static Vector4 ReadVector4(IReadOnlyDictionary<string, object?> entry, string key)
    {
        Span<float> v = stackalloc float[4];
        ReadFloats(entry, key, v);
        return new Vector4(v[0], v[1], v[2], v[3]);
    }

    /// <summary>Read a fixed-length 4-element quaternion array (x, y, z, w).</summary>
    public static Quaternion ReadQuaternion(IReadOnlyDictionary<string, object?> entry, string key)
    {
        Span<float> v = stackalloc float[4];
        ReadFloats(entry, key, v);
        return new Quaternion(v[0], v[1], v[2], v[3]);
    }

    /// <summary>
    /// Read a fixed-length 4-element color array: sRGB red, green, blue and alpha as authored,
    /// each in [0, 1].
    /// </summary>
    public static Color ReadColor(IReadOnlyDictionary<string, object?> entry, string key)
    {
        Span<float> v = stackalloc float[4];
        ReadFloats(entry, key, v);
        foreach (float component in v)
        {
            if (!float.IsFinite(component) || component < 0f || component > 1f)
                throw new FormatException($"timeline TOML: '{key}' color components must be within [0, 1]");
        }
        return new Color(v[0], v[1], v[2], v[3]);
    }

    private static void ReadFloats(IReadOnlyDictionary<string, object?> entry, string key, Span<float> values)
    {
        if (!entry.TryGetValue(key, out var raw) || raw is not System.Collections.IEnumerable enumerable)
            throw new FormatException($"timeline TOML: '{key}' must be a {values.Length}-element array");
        int count = 0;
        foreach (var element in enumerable)
        {
            float value = ConvertToFloat(element, key);
            if (count < values.Length)
                values[count] = value;
            count++;
        }
        if (count != values.Length)
            throw new FormatException($"timeline TOML: '{key}' expected {values.Length} values, got {count}");
    }

    /// <summary>Read a list of nested tables (e.g. a clip's <c>keyframes</c>).</summary>
    public static IReadOnlyList<IReadOnlyDictionary<string, object?>> ReadTableList(
        IReadOnlyDictionary<string, object?> entry,
        string key
    ) =>
        TryReadTableList(entry, key, out var items)
            ? items
            : throw new FormatException($"timeline TOML: missing required list key '{key}'");

    internal static bool TryReadTableList(
        IReadOnlyDictionary<string, object?> entry,
        string key,
        out IReadOnlyList<IReadOnlyDictionary<string, object?>> items
    )
    {
        if (!entry.TryGetValue(key, out var raw) || raw is not System.Collections.IEnumerable enumerable)
        {
            items = Array.Empty<IReadOnlyDictionary<string, object?>>();
            return false;
        }

        var list = new List<IReadOnlyDictionary<string, object?>>();
        foreach (var element in enumerable)
        {
            if (element is IReadOnlyDictionary<string, object?> dict)
                list.Add(dict);
            else if (element is IDictionary<string, object?> mut)
                list.Add((IReadOnlyDictionary<string, object?>)mut);
            else
                throw new FormatException(
                    $"timeline TOML: list '{key}' must contain table elements, found {element?.GetType()}"
                );
        }
        items = list;
        return true;
    }

    /// <summary>
    /// Read the <see cref="CurveInterpolation"/> from the flat <c>"interpolation"</c>
    /// key; defaults to <see cref="CurveInterpolation.Linear"/> when absent.
    /// </summary>
    public static CurveInterpolation ReadInterpolationMode(IReadOnlyDictionary<string, object?> entry)
    {
        if (entry.ContainsKey("curve"))
            throw new FormatException("timeline TOML: unsupported key 'curve'");
        if (ReadStringOrNull(entry, "interpolation") is { } flat)
            return ParseInterpolation(flat);
        return CurveInterpolation.Linear;
    }

    private static CurveInterpolation ParseInterpolation(string raw) =>
        DataValueReader.TryParseEnum(raw, out CurveInterpolation mode)
            ? mode
            : throw new FormatException($"timeline TOML: unknown interpolation mode '{raw}'");

    internal static float ConvertToFloat(object? raw, string field) =>
        raw switch
        {
            null => throw new FormatException($"timeline TOML: '{field}' is null"),
            float f => f,
            double d => (float)d,
            int i => i,
            long l => l,
            _ => throw new FormatException(
                $"timeline TOML: '{field}' cannot be converted to float (got {raw.GetType()})"
            ),
        };
}
