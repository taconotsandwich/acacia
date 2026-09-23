using Acacia.Engine.Animation;
using Acacia.Engine.Serialization;
using Acacia.Engine.Tweening;
using static Acacia.Engine.Timeline.TimelineTomlReaders;

namespace Acacia.Engine.Timeline;

public static partial class TimelineTomlLoader
{

    private static TrackGroup LoadGroup(IReadOnlyDictionary<string, object?> entry)
    {
        RejectUnknownKeys(entry, "id", "name", "tracks");
        var id = new TimelineGroupId(ReadString(entry, "id"));
        string name = ReadString(entry, "name");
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
        if (TimelineRegistry.TryBuiltInTypeName(typeName, out BuiltinTrackTypeId id))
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
        if (TimelineRegistry.TryBuiltInTypeName(typeName, out BuiltinMarkerTypeId id))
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

    private static readonly string[] TrackKeys = ["id", "name", "type", "binding", "clips", "muted", "locked"];

    private static readonly string[] ClipKeys =
    [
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
    ];

    private static readonly string[] CurveClipKeys = [.. ClipKeys, "interpolation", "keyframes"];

    private static string[] BuiltinTrackKeys(string typeName)
    {
        var baseKeys = TrackKeys;
        return typeName switch
        {
            "AnimationOverride" => baseKeys.Concat(new[] { "parameter" }).ToArray(),
            "MethodCall" => baseKeys.Concat(new[] { "component", "method" }).ToArray(),
            _ => baseKeys,
        };
    }

    private static string[] BuiltinClipKeys(string typeName)
    {
        var baseKeys = ClipKeys;
        return typeName switch
        {
            "TransformPosition" or "TransformRotation" or "TransformScale" or "AnimationOverride" =>
                CurveClipKeys,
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


    private static Ease ParseEase(string raw) =>
        DataValueReader.TryParseEnum(raw, out Ease ease)
            ? ease
            : throw new FormatException($"timeline TOML: unknown ease '{raw}'");

    private static ClipExtrapolation ParseExtrapolation(string raw) =>
        DataValueReader.TryParseEnum(raw, out ClipExtrapolation mode)
            ? mode
            : throw new FormatException($"timeline TOML: unknown clip extrapolation mode '{raw}'");

    private static TimelineBindingKind ParseBindingKind(string raw) =>
        DataValueReader.TryParseEnum(raw, out TimelineBindingKind kind)
            ? kind
            : throw new FormatException($"timeline TOML: unknown binding kind '{raw}'");

    private static TimelineControlMode ParseControlMode(string raw) =>
        DataValueReader.TryParseEnum(raw, out TimelineControlMode mode)
            ? mode
            : throw new FormatException($"timeline TOML: unknown control mode '{raw}'");

    /// <summary>
    /// Read an asset reference from a document string: empty is <c>Empty</c>, an asset id is
    /// that asset, and anything else fails the load naming <paramref name="field"/>.
    /// </summary>
    internal static AssetRef<T> ParseAssetRef<T>(string raw, string field) where T : Asset
    {
        if (string.IsNullOrEmpty(raw)) return AssetRef<T>.Empty;
        return AssetRef<T>.TryParse(raw, out var parsed)
            ? parsed
            : throw new FormatException($"timeline TOML: invalid {field} asset id '{raw}'");
    }

}
