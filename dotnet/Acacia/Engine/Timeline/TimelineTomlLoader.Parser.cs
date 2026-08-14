#if ACACIA_EDITOR
using System.Numerics;
using Acacia.Engine.Animation;
using Acacia.Engine.Tweening;

namespace Acacia.Engine.Timeline;

public static partial class TimelineTomlLoader
{

    private static TrackGroup LoadGroup(IReadOnlyDictionary<string, object?> entry)
    {
        RejectUnknownKeys(entry, "id", "name", "tracks");
        var id = new TimelineGroupId(ReadString(entry, "id", required: true)!);
        string name = ReadString(entry, "name", required: true)!;
        var trackIds = new List<TimelineTrackId>();
        if (TryReadRawList(entry, "tracks", out var raw))
        {
            foreach (var item in raw)
            {
                if (item is not string trackId)
                    throw new FormatException(
                        $"timeline TOML: tracks element must be a track id string (got {item?.GetType()})");
                trackIds.Add(new TimelineTrackId(trackId));
            }
        }
        return new TrackGroup(id, name, trackIds);
    }

    // -----------------------------------------------------------------
    // Track-type id lookup
    // -----------------------------------------------------------------

    /// <summary>
    /// Map a TOML <c>type = "..."</c> name to the generated <see cref="BuiltinTrackTypeId"/>.
    /// Unknown names are rejected. Custom track types must be registered by name before
    /// loading the TOML that references them.
    /// </summary>
    private static TrackTypeId LookupTrackTypeId(string typeName)
    {
        if (Enum.TryParse<BuiltinTrackTypeId>(typeName, ignoreCase: false, out var id))
            return id.AsHandle();
        if (TimelineRegistry.TryResolveTrackType(typeName, out var customId))
            return customId;
        throw new FormatException($"timeline TOML: unknown track type '{typeName}'");
    }

    /// <summary>
    /// Map a TOML <c>type = "..."</c> marker type name to a built-in or registered marker id.
    /// </summary>
    private static MarkerTypeId LookupMarkerTypeId(string typeName)
    {
        if (Enum.TryParse<BuiltinMarkerTypeId>(typeName, ignoreCase: false, out var id))
            return id.AsHandle();
        if (TimelineRegistry.TryResolveMarkerType(typeName, out var customId))
            return customId;
        throw new FormatException($"timeline TOML: unknown marker type '{typeName}'");
    }

    private static void RejectUnknownKeys(
        IReadOnlyDictionary<string, object?> entry,
        params string[] allowedKeys)
    {
        var allowed = new HashSet<string>(allowedKeys, StringComparer.Ordinal);
        foreach (var key in entry.Keys)
        {
            if (!allowed.Contains(key))
                throw new FormatException($"timeline TOML: unsupported key '{key}'");
        }
    }

    private static string[] BuiltinTrackKeys(string typeName)
    {
        var baseKeys = new[] { "id", "name", "type", "binding", "clips", "muted", "locked" };
        return typeName switch
        {
            "AnimationOverride" => baseKeys.Concat(new[] { "parameter" }).ToArray(),
            "MethodCall" => baseKeys.Concat(new[] { "component", "method" }).ToArray(),
            _ => baseKeys,
        };
    }

    private static string[] BuiltinClipKeys(string typeName)
    {
        var baseKeys = new[]
        {
            "id",
            "start",
            "duration",
            "speed",
            "blend_in",
            "blend_out",
            "blend_in_curve",
            "blend_out_curve",
            "pre_extrapolation",
            "post_extrapolation",
        };

        return typeName switch
        {
            "TransformPosition" or "TransformRotation" or "TransformScale" or "AnimationOverride" =>
                baseKeys.Concat(new[] { "interpolation", "keyframes" }).ToArray(),
            "Activation" => baseKeys.Concat(new[] { "active_when_in_clip" }).ToArray(),
            "Audio" => baseKeys.Concat(new[] { "sound", "fade_out" }).ToArray(),
            "MethodCall" => baseKeys,
            "Control" => baseKeys.Concat(new[] { "binding", "mode" }).ToArray(),
            "NestedTimeline" => baseKeys.Concat(new[] { "binding" }).ToArray(),
            "CameraCut" => baseKeys.Concat(new[] { "camera" }).ToArray(),
            "CameraBlend" => baseKeys.Concat(new[] { "from_camera", "to_camera", "blend_curve" }).ToArray(),
            "Playable" => baseKeys.Concat(new[] { "binding" }).ToArray(),
            _ => baseKeys,
        };
    }

    private static bool IsBuiltinTrackTypeName(string typeName) =>
        typeName is "TransformPosition"
            or "TransformRotation"
            or "TransformScale"
            or "Activation"
            or "Control"
            or "NestedTimeline"
            or "CameraCut"
            or "CameraBlend"
            or "Playable"
            or "MethodCall"
            or "AnimationOverride"
            or "Audio";

    // -----------------------------------------------------------------
    // Primitive readers -- handle TOML numeric type normalization without accepting strings.
    // -----------------------------------------------------------------

    private static float ReadFloat(IReadOnlyDictionary<string, object?> entry, string key,
        bool required, float defaultValue = 0f)
    {
        if (!entry.TryGetValue(key, out var raw) || raw is null)
        {
            if (required) throw new FormatException($"timeline TOML: missing required key '{key}'");
            return defaultValue;
        }
        return ConvertToFloat(raw, key);
    }

    private static bool TryReadFloat(IReadOnlyDictionary<string, object?> entry, string key, out float value)
    {
        if (entry.TryGetValue(key, out var raw) && raw is not null)
        {
            value = ConvertToFloat(raw, key);
            return true;
        }
        value = 0f;
        return false;
    }

    private static string? ReadString(IReadOnlyDictionary<string, object?> entry, string key, bool required)
    {
        if (entry.TryGetValue(key, out var raw) && raw is string s) return s;
        if (required) throw new FormatException($"timeline TOML: missing required string key '{key}'");
        return null;
    }

    private static bool TryReadString(IReadOnlyDictionary<string, object?> entry, string key, out string? value)
    {
        if (entry.TryGetValue(key, out var raw) && raw is string s) { value = s; return true; }
        value = null;
        return false;
    }

    private static bool ReadBool(IReadOnlyDictionary<string, object?> entry, string key,
        bool required, bool defaultValue = false)
    {
        if (entry.TryGetValue(key, out var raw) && raw is bool b) return b;
        if (required) throw new FormatException($"timeline TOML: missing required bool key '{key}'");
        return defaultValue;
    }

    private static bool TryReadBool(IReadOnlyDictionary<string, object?> entry, string key, out bool value)
    {
        if (entry.TryGetValue(key, out var raw) && raw is bool b) { value = b; return true; }
        value = false;
        return false;
    }

    private static IReadOnlyList<IReadOnlyDictionary<string, object?>> ReadList(
        IReadOnlyDictionary<string, object?> entry, string key)
    {
        if (!TryReadList(entry, key, out var items))
            throw new FormatException($"timeline TOML: missing required list key '{key}'");
        return items;
    }

    private static bool TryReadList(IReadOnlyDictionary<string, object?> entry, string key,
        out IReadOnlyList<IReadOnlyDictionary<string, object?>> items)
    {
        if (entry.TryGetValue(key, out var raw) && raw is System.Collections.IEnumerable enumerable)
        {
            var list = new List<IReadOnlyDictionary<string, object?>>();
            foreach (var element in enumerable)
            {
                if (element is IReadOnlyDictionary<string, object?> dict) list.Add(dict);
                else if (element is IDictionary<string, object?> mut) list.Add((IReadOnlyDictionary<string, object?>)mut);
                else throw new FormatException(
                    $"timeline TOML: list '{key}' must contain table elements, found {element?.GetType()}");
            }
            items = list;
            return true;
        }
        items = Array.Empty<IReadOnlyDictionary<string, object?>>();
        return false;
    }

    private static bool TryReadRawList(IReadOnlyDictionary<string, object?> entry, string key,
        out IReadOnlyList<object?> items)
    {
        if (entry.TryGetValue(key, out var raw) && raw is System.Collections.IEnumerable enumerable)
        {
            var list = new List<object?>();
            foreach (var element in enumerable) list.Add(element);
            items = list;
            return true;
        }
        items = Array.Empty<object?>();
        return false;
    }

    private static IReadOnlyDictionary<string, string> ReadPayload(IReadOnlyDictionary<string, object?> entry)
    {
        if (!entry.TryGetValue("payload", out var raw) || raw is null)
            return new Dictionary<string, string>(StringComparer.Ordinal);

        var payload = new Dictionary<string, string>(StringComparer.Ordinal);
        if (raw is IReadOnlyDictionary<string, object?> readOnly)
        {
            foreach (var (key, value) in readOnly)
                AddPayloadValue(payload, key, value);
            return payload;
        }
        if (raw is IDictionary<string, object?> mutable)
        {
            foreach (var (key, value) in mutable)
                AddPayloadValue(payload, key, value);
            return payload;
        }
        throw new FormatException(
            $"timeline TOML: payload must be an inline table with string values (got {raw.GetType()})");
    }

    private static void AddPayloadValue(Dictionary<string, string> payload, string key, object? value)
    {
        if (value is not string text)
            throw new FormatException(
                $"timeline TOML: payload key '{key}' must be a string value (got {value?.GetType()})");
        payload[key] = text;
    }

    private static Vector3 ReadVector3(IReadOnlyDictionary<string, object?> entry, string key)
    {
        if (!entry.TryGetValue(key, out var raw) || raw is not System.Collections.IEnumerable enumerable)
            throw new FormatException($"timeline TOML: '{key}' must be a 3-element array");
        var floats = new List<float>();
        foreach (var v in enumerable) floats.Add(ConvertToFloat(v, key));
        if (floats.Count != 3) throw new FormatException($"timeline TOML: '{key}' expected 3 values, got {floats.Count}");
        return new Vector3(floats[0], floats[1], floats[2]);
    }

    private static Quaternion ReadQuaternion(IReadOnlyDictionary<string, object?> entry, string key)
    {
        if (!entry.TryGetValue(key, out var raw) || raw is not System.Collections.IEnumerable enumerable)
            throw new FormatException($"timeline TOML: '{key}' must be a 4-element array");
        var floats = new List<float>();
        foreach (var v in enumerable) floats.Add(ConvertToFloat(v, key));
        if (floats.Count != 4) throw new FormatException($"timeline TOML: '{key}' expected 4 values, got {floats.Count}");
        return new Quaternion(floats[0], floats[1], floats[2], floats[3]);
    }

    private static InterpolationMode ReadInterpolationMode(IReadOnlyDictionary<string, object?> entry)
    {
        if (TryReadString(entry, "interpolation", out var s) && s is not null) return ParseInterpolation(s);
        return InterpolationMode.Linear;
    }

    private static InterpolationMode ParseInterpolation(string raw) =>
        Enum.TryParse<InterpolationMode>(raw, ignoreCase: false, out var mode)
            ? mode
            : throw new FormatException($"timeline TOML: unknown interpolation mode '{raw}'");

    private static Ease ParseEase(string raw) =>
        Enum.TryParse<Ease>(raw, ignoreCase: false, out var ease)
            ? ease
            : throw new FormatException($"timeline TOML: unknown ease '{raw}'");

    private static ClipExtrapolation ParseExtrapolation(string raw) =>
        Enum.TryParse<ClipExtrapolation>(raw, ignoreCase: false, out var mode)
            ? mode
            : throw new FormatException($"timeline TOML: unknown clip extrapolation mode '{raw}'");

    private static TimelineBindingKind ParseBindingKind(string raw) =>
        Enum.TryParse<TimelineBindingKind>(raw, ignoreCase: false, out var kind)
            ? kind
            : throw new FormatException($"timeline TOML: unknown binding kind '{raw}'");

    private static TimelineControlMode ParseControlMode(string raw) =>
        Enum.TryParse<TimelineControlMode>(raw, ignoreCase: false, out var mode)
            ? mode
            : throw new FormatException($"timeline TOML: unknown control mode '{raw}'");

    private static AssetRef<AudioClipAsset> ParseAudioRef(string? raw)
    {
        if (string.IsNullOrWhiteSpace(raw)) return AssetRef<AudioClipAsset>.Empty;
        return AssetRef<AudioClipAsset>.TryParse(raw, out var parsed)
            ? parsed
            : AssetRef<AudioClipAsset>.From(AssetId.FromStableName(raw));
    }

    private static float ConvertToFloat(object? raw, string field) => raw switch
    {
        null => throw new FormatException($"timeline TOML: '{field}' is null"),
        float f => f,
        double d => (float)d,
        int i => i,
        long l => l,
        _ => throw new FormatException($"timeline TOML: '{field}' cannot be converted to float (got {raw.GetType()})"),
    };

}
#endif
