#if ACACIA_EDITOR
using System.Numerics;
using Acacia.Engine.Animation;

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
public static class TimelineTomlReaders
{
    /// <summary>Read a required float; accepts long/int/double/float TOML scalars.</summary>
    public static float ReadFloat(IReadOnlyDictionary<string, object?> entry, string key)
    {
        if (!entry.TryGetValue(key, out var raw) || raw is null)
            throw new FormatException($"timeline TOML: missing required key '{key}'");
        return ConvertToFloat(raw, key);
    }

    /// <summary>Read an optional float; returns <paramref name="defaultValue"/> when absent.</summary>
    public static float ReadFloatOrDefault(
        IReadOnlyDictionary<string, object?> entry, string key, float defaultValue = 0f)
    {
        if (!entry.TryGetValue(key, out var raw) || raw is null) return defaultValue;
        return ConvertToFloat(raw, key);
    }

    /// <summary>Read a required string.</summary>
    public static string ReadString(IReadOnlyDictionary<string, object?> entry, string key)
    {
        if (entry.TryGetValue(key, out var raw) && raw is string s) return s;
        throw new FormatException($"timeline TOML: missing required string key '{key}'");
    }

    /// <summary>Read an optional string; returns null when absent.</summary>
    public static string? ReadStringOrNull(IReadOnlyDictionary<string, object?> entry, string key)
        => entry.TryGetValue(key, out var raw) && raw is string s ? s : null;

    /// <summary>Read an optional bool.</summary>
    public static bool ReadBoolOrDefault(
        IReadOnlyDictionary<string, object?> entry, string key, bool defaultValue = false)
        => entry.TryGetValue(key, out var raw) && raw is bool b ? b : defaultValue;

    /// <summary>Read a fixed-length 3-element vector array.</summary>
    public static Vector3 ReadVector3(IReadOnlyDictionary<string, object?> entry, string key)
    {
        if (!entry.TryGetValue(key, out var raw) || raw is not System.Collections.IEnumerable enumerable)
            throw new FormatException($"timeline TOML: '{key}' must be a 3-element array");
        var floats = new List<float>();
        foreach (var v in enumerable) floats.Add(ConvertToFloat(v, key));
        if (floats.Count != 3)
            throw new FormatException($"timeline TOML: '{key}' expected 3 values, got {floats.Count}");
        return new Vector3(floats[0], floats[1], floats[2]);
    }

    /// <summary>Read a fixed-length 4-element quaternion array (x, y, z, w).</summary>
    public static Quaternion ReadQuaternion(IReadOnlyDictionary<string, object?> entry, string key)
    {
        if (!entry.TryGetValue(key, out var raw) || raw is not System.Collections.IEnumerable enumerable)
            throw new FormatException($"timeline TOML: '{key}' must be a 4-element array");
        var floats = new List<float>();
        foreach (var v in enumerable) floats.Add(ConvertToFloat(v, key));
        if (floats.Count != 4)
            throw new FormatException($"timeline TOML: '{key}' expected 4 values, got {floats.Count}");
        return new Quaternion(floats[0], floats[1], floats[2], floats[3]);
    }

    /// <summary>Read a list of nested tables (e.g. a clip's <c>keyframes</c>).</summary>
    public static IReadOnlyList<IReadOnlyDictionary<string, object?>> ReadTableList(
        IReadOnlyDictionary<string, object?> entry, string key)
    {
        if (!entry.TryGetValue(key, out var raw) || raw is not System.Collections.IEnumerable enumerable)
            throw new FormatException($"timeline TOML: missing required list key '{key}'");

        var list = new List<IReadOnlyDictionary<string, object?>>();
        foreach (var element in enumerable)
        {
            if (element is IReadOnlyDictionary<string, object?> dict) list.Add(dict);
            else if (element is IDictionary<string, object?> mut)
                list.Add((IReadOnlyDictionary<string, object?>)mut);
            else throw new FormatException(
                $"timeline TOML: list '{key}' must contain table elements, found {element?.GetType()}");
        }
        return list;
    }

    /// <summary>
    /// Read the <see cref="InterpolationMode"/> from the flat <c>"interpolation"</c>
    /// key; defaults to <see cref="InterpolationMode.Linear"/> when absent.
    /// </summary>
    public static InterpolationMode ReadInterpolationMode(IReadOnlyDictionary<string, object?> entry)
    {
        if (entry.ContainsKey("curve"))
            throw new FormatException("timeline TOML: unsupported key 'curve'");
        if (ReadStringOrNull(entry, "interpolation") is { } flat)
            return ParseInterpolation(flat);
        return InterpolationMode.Linear;
    }

    private static InterpolationMode ParseInterpolation(string raw) =>
        Enum.TryParse<InterpolationMode>(raw, ignoreCase: false, out var mode)
            ? mode
            : throw new FormatException($"timeline TOML: unknown interpolation mode '{raw}'");

    internal static float ConvertToFloat(object? raw, string field) => raw switch
    {
        null => throw new FormatException($"timeline TOML: '{field}' is null"),
        float f => f,
        double d => (float)d,
        int i => i,
        long l => l,
        _ => throw new FormatException(
            $"timeline TOML: '{field}' cannot be converted to float (got {raw.GetType()})"),
    };
}
#endif
