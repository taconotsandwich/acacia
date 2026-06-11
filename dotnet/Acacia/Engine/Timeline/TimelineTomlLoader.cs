using System.Numerics;
using Acacia.Engine.Tweening;

namespace Acacia.Engine.Timeline;

/// <summary>
/// Constructs a <see cref="TimelineAsset"/> from a pre-deserialized dictionary representation
/// of the spec section 10 inline TOML schema. The caller is responsible for parsing the TOML
/// string itself (engine deserializers hand over already-typed maps).
/// </summary>
/// <remarks>
/// <para>
/// Expected input shape (matching the design notes section 10):
/// </para>
/// <code>
/// {
///   "schema":      "acacia.timeline.v1",
///   "duration":    double,
///   "bindings":    IReadOnlyList&lt;IReadOnlyDictionary&lt;string, object&gt;&gt; {
///                    "id":       string,
///                    "kind":     "Entity" | "Timeline" | "Asset" | "CameraRig" | "TimeControl",
///                    "required": bool
///                  },
///   "tracks":      IReadOnlyList&lt;IReadOnlyDictionary&lt;string, object&gt;&gt; {
///                    "id":      string,
///                    "name":    string,
///                    "type":    string,                // matches a TrackTypeDef name from timeline.toml
///                    "binding": string,                // references a binding slot id
///                    "locked":  bool,
///                    "clips":   IReadOnlyList&lt;IReadOnlyDictionary&lt;string, object&gt;&gt; { ... }
///                  },
///   "markers":     IReadOnlyList&lt;IReadOnlyDictionary&lt;string, object&gt;&gt; {
///                    "id":      string,
///                    "type":    string,
///                    "time":    double,
///                    "binding": string,
///                    "payload": IReadOnlyDictionary&lt;string, string&gt;
///                  },
///   "groups":      IReadOnlyList&lt;IReadOnlyDictionary&lt;string, object&gt;&gt; { ... }
/// }
/// </code>
/// <para>
/// Floating timeline values may arrive as <c>long</c>, <c>int</c>, <c>double</c>, or
/// <c>float</c> because different TOML deserializers normalize to different numeric types;
/// integer fields accept only integer numeric types. Sequences accept either C# arrays or
/// <c>IList</c>.
/// </para>
/// </remarks>
public static class TimelineTomlLoader
{
    /// <summary>Construct a <see cref="TimelineAsset"/> from the deserialized timeline block.</summary>
    public static TimelineAsset Load(IReadOnlyDictionary<string, object?> timeline)
    {
        ArgumentNullException.ThrowIfNull(timeline);
        RejectUnknownKeys(timeline, "schema", "duration", "bindings", "tracks", "markers", "groups");
        string schema = ReadString(timeline, "schema", required: true)!;
        if (!string.Equals(schema, TimelineAsset.V1Schema, StringComparison.Ordinal))
            throw new FormatException(
                $"timeline TOML: schema must be '{TimelineAsset.V1Schema}'");
        float duration = ReadFloat(timeline, "duration", required: true);

        var bindings = new List<TimelineBindingSlot>();
        if (TryReadList(timeline, "bindings", out var bindingEntries))
        {
            foreach (var entry in bindingEntries)
                bindings.Add(LoadBinding(entry));
        }

        var tracks = new List<TimelineTrack>();
        if (TryReadList(timeline, "tracks", out var trackEntries))
        {
            foreach (var entry in trackEntries)
                tracks.Add(LoadTrack(entry));
        }

        var markers = new List<TimelineMarker>();
        if (TryReadList(timeline, "markers", out var markerEntries))
        {
            foreach (var entry in markerEntries)
                markers.Add(LoadMarker(entry));
        }

        var groups = new List<TrackGroup>();
        if (TryReadList(timeline, "groups", out var groupEntries))
        {
            foreach (var entry in groupEntries)
                groups.Add(LoadGroup(entry));
        }

        return new TimelineAsset(schema, duration, bindings, tracks, markers, groups);
    }

    private static TimelineBindingSlot LoadBinding(IReadOnlyDictionary<string, object?> entry)
    {
        RejectUnknownKeys(entry, "id", "kind", "required");
        var id = new TimelineBindingId(ReadString(entry, "id", required: true)!);
        var kind = ParseBindingKind(ReadString(entry, "kind", required: true)!);
        bool required = ReadBool(entry, "required", required: false, defaultValue: true);
        return new TimelineBindingSlot(id, kind, required);
    }

    // -----------------------------------------------------------------
    // Tracks
    // -----------------------------------------------------------------

    private static TimelineTrack LoadTrack(IReadOnlyDictionary<string, object?> entry)
    {
        string typeName = ReadString(entry, "type", required: true)!;
        if (IsBuiltinTrackTypeName(typeName))
            RejectUnknownKeys(entry, BuiltinTrackKeys(typeName));
        var id = new TimelineTrackId(ReadString(entry, "id", required: true)!);
        string name = ReadString(entry, "name", required: true)!;
        var bindingId = new TimelineBindingId(ReadString(entry, "binding", required: true)!);
        TrackTypeId typeId = LookupTrackTypeId(typeName);

        var track = new TimelineTrack(id, name, typeId, bindingId);
        if (TryReadList(entry, "clips", out var clipEntries))
        {
            foreach (var clipEntry in clipEntries)
                track.AddClip(LoadClip(typeName, entry, clipEntry));
        }

        if (TryReadBool(entry, "muted", out bool muted)) track.Muted = muted;
        if (TryReadBool(entry, "locked", out bool locked)) track.Locked = locked;

        return track;
    }

    private static TimelineClip LoadClip(
        string trackTypeName,
        IReadOnlyDictionary<string, object?> trackEntry,
        IReadOnlyDictionary<string, object?> clipEntry)
    {
        float startTime = ReadFloat(clipEntry, "start", required: true);
        float duration = ReadFloat(clipEntry, "duration", required: false, defaultValue: 0f);
        var id = new TimelineClipId(ReadString(clipEntry, "id", required: true)!);
        if (IsBuiltinTrackTypeName(trackTypeName))
            RejectUnknownKeys(clipEntry, BuiltinClipKeys(trackTypeName));

        TimelineClip clip;
        if (IsBuiltinTrackTypeName(trackTypeName))
        {
            clip = trackTypeName switch
            {
                "TransformPosition" or "TransformScale" =>
                    BuildCurveClipVec3(id, startTime, duration, clipEntry),
                "TransformRotation" =>
                    BuildCurveClipQuat(id, startTime, duration, clipEntry),
                "AnimationOverride" =>
                    BuildAnimationOverrideClip(id, startTime, duration, trackEntry, clipEntry),
                "Activation" => BuildActivationClip(id, startTime, duration, trackEntry, clipEntry),
                "Control" => BuildControlClip(id, startTime, duration, clipEntry),
                "NestedTimeline" => BuildNestedTimelineClip(id, startTime, duration, clipEntry),
                "CameraCut" => BuildCameraCutClip(id, startTime, duration, clipEntry),
                "CameraBlend" => BuildCameraBlendClip(id, startTime, duration, clipEntry),
                "Playable" => BuildPlayableClip(id, startTime, duration, clipEntry),
                "MethodCall" => new TimelineMethodCallClip(
                    id,
                    startTime,
                    componentTypeName: ReadString(trackEntry, "component", required: true)!,
                    methodName: ReadString(trackEntry, "method", required: true)!),
                "Audio" => BuildAudioClip(id, startTime, duration, clipEntry),
                _ => throw new InvalidOperationException(
                    $"timeline TOML: built-in track type '{trackTypeName}' has no clip builder"),
            };
        }
        else if (TimelineClipBuilderRegistry.TryGet(trackTypeName, out var custom) && custom is not null)
        {
            clip = custom(id, startTime, duration, trackEntry, clipEntry);
        }
        else
        {
            throw new FormatException(
                $"timeline TOML: track type '{trackTypeName}' requires a registered clip builder");
        }

        ApplyClipTimingOptions(clip, clipEntry);
        return clip;
    }

    private static TimelineControlClip BuildControlClip(
        TimelineClipId id,
        float startTime,
        float duration,
        IReadOnlyDictionary<string, object?> clipEntry)
    {
        return new TimelineControlClip(
            id,
            startTime,
            duration,
            new TimelineBindingId(ReadString(clipEntry, "binding", required: true)!),
            ParseControlMode(ReadString(clipEntry, "mode", required: true)!));
    }

    private static TimelineNestedTimelineClip BuildNestedTimelineClip(
        TimelineClipId id,
        float startTime,
        float duration,
        IReadOnlyDictionary<string, object?> clipEntry)
    {
        return new TimelineNestedTimelineClip(
            id,
            startTime,
            duration,
            new TimelineBindingId(ReadString(clipEntry, "binding", required: true)!));
    }

    private static TimelineCameraCutClip BuildCameraCutClip(
        TimelineClipId id,
        float startTime,
        float duration,
        IReadOnlyDictionary<string, object?> clipEntry)
    {
        return new TimelineCameraCutClip(
            id,
            startTime,
            duration,
            new TimelineBindingId(ReadString(clipEntry, "camera", required: true)!));
    }

    private static TimelineCameraBlendClip BuildCameraBlendClip(
        TimelineClipId id,
        float startTime,
        float duration,
        IReadOnlyDictionary<string, object?> clipEntry)
    {
        var blendCurve = TryReadString(clipEntry, "blend_curve", out var rawCurve) && rawCurve is not null
            ? ParseEase(rawCurve)
            : Ease.Linear;
        return new TimelineCameraBlendClip(
            id,
            startTime,
            duration,
            new TimelineBindingId(ReadString(clipEntry, "from_camera", required: true)!),
            new TimelineBindingId(ReadString(clipEntry, "to_camera", required: true)!),
            blendCurve);
    }

    private static TimelinePlayableClip BuildPlayableClip(
        TimelineClipId id,
        float startTime,
        float duration,
        IReadOnlyDictionary<string, object?> clipEntry)
    {
        return new TimelinePlayableClip(
            id,
            startTime,
            duration,
            new TimelineBindingId(ReadString(clipEntry, "binding", required: true)!));
    }

    private static TimelineCurveClip<Vector3> BuildCurveClipVec3(
        TimelineClipId id, float startTime, float duration, IReadOnlyDictionary<string, object?> clipEntry)
    {
        var interp = ReadInterpolationMode(clipEntry);
        var keyframes = ReadList(clipEntry, "keyframes");
        var typed = new List<Keyframe<Vector3>>();
        foreach (var k in keyframes)
        {
            RejectUnknownKeys(k, "time", "value");
            float time = ReadFloat(k, "time", required: true);
            var value = ReadVector3(k, "value");
            typed.Add(new Keyframe<Vector3>(time, value));
        }
        return new TimelineCurveClip<Vector3>(id, startTime, duration, new AnimationCurve<Vector3>(typed, interp));
    }

    private static TimelineCurveClip<Quaternion> BuildCurveClipQuat(
        TimelineClipId id, float startTime, float duration, IReadOnlyDictionary<string, object?> clipEntry)
    {
        var interp = ReadInterpolationMode(clipEntry);
        var keyframes = ReadList(clipEntry, "keyframes");
        var typed = new List<Keyframe<Quaternion>>();
        foreach (var k in keyframes)
        {
            RejectUnknownKeys(k, "time", "value");
            float time = ReadFloat(k, "time", required: true);
            var value = ReadQuaternion(k, "value");
            typed.Add(new Keyframe<Quaternion>(time, value));
        }
        return new TimelineCurveClip<Quaternion>(id, startTime, duration, new AnimationCurve<Quaternion>(typed, interp));
    }

    private static TimelineCurveClip<float> BuildCurveClipFloat(
        TimelineClipId id, float startTime, float duration, IReadOnlyDictionary<string, object?> clipEntry)
    {
        var interp = ReadInterpolationMode(clipEntry);
        var keyframes = ReadList(clipEntry, "keyframes");
        var typed = new List<Keyframe<float>>();
        foreach (var k in keyframes)
        {
            RejectUnknownKeys(k, "time", "value");
            float time = ReadFloat(k, "time", required: true);
            float value = ReadFloat(k, "value", required: true);
            typed.Add(new Keyframe<float>(time, value));
        }
        return new TimelineCurveClip<float>(id, startTime, duration, new AnimationCurve<float>(typed, interp));
    }

    private static TimelineAnimationOverrideClip BuildAnimationOverrideClip(
        TimelineClipId id,
        float startTime,
        float duration,
        IReadOnlyDictionary<string, object?> trackEntry,
        IReadOnlyDictionary<string, object?> clipEntry)
    {
        var curveClip = BuildCurveClipFloat(id, startTime, duration, clipEntry);
        string parameterName = ReadString(trackEntry, "parameter", required: true)!;
        return new TimelineAnimationOverrideClip(id, startTime, duration, curveClip.Curve, parameterName);
    }

    private static TimelineAudioClip BuildAudioClip(
        TimelineClipId id,
        float startTime,
        float duration,
        IReadOnlyDictionary<string, object?> clipEntry)
    {
        string sound = ReadString(clipEntry, "sound", required: true)!;
        var clip = new TimelineAudioClip(id, startTime, duration, ParseAudioRef(sound));
        if (TryReadFloat(clipEntry, "fade_out", out float fadeOut))
        {
            clip.FadeOutSeconds = fadeOut;
        }
        return clip;
    }

    private static TimelineActivationClip BuildActivationClip(
        TimelineClipId id,
        float startTime,
        float duration,
        IReadOnlyDictionary<string, object?> trackEntry,
        IReadOnlyDictionary<string, object?> clipEntry)
    {
        return new TimelineActivationClip(id, startTime, duration)
        {
            ActiveWhenInClip = TryReadBool(clipEntry, "active_when_in_clip", out bool clipValue)
                ? clipValue
                : true,
        };
    }

    private static void ApplyClipTimingOptions(TimelineClip clip, IReadOnlyDictionary<string, object?> entry)
    {
        if (TryReadFloat(entry, "speed", out float speed)) clip.SpeedMultiplier = speed;
        if (TryReadFloat(entry, "blend_in", out float bin)) clip.BlendInDuration = bin;
        if (TryReadFloat(entry, "blend_out", out float bout)) clip.BlendOutDuration = bout;
        if (TryReadString(entry, "blend_in_curve", out string? bic) && bic is not null)
            clip.BlendInCurve = ParseEase(bic);
        if (TryReadString(entry, "blend_out_curve", out string? boc) && boc is not null)
            clip.BlendOutCurve = ParseEase(boc);
        if (TryReadString(entry, "pre_extrapolation", out string? pre) && pre is not null)
            clip.PreExtrapolation = ParseExtrapolation(pre);
        if (TryReadString(entry, "post_extrapolation", out string? post) && post is not null)
            clip.PostExtrapolation = ParseExtrapolation(post);
    }

    // -----------------------------------------------------------------
    // Markers + groups
    // -----------------------------------------------------------------

    private static TimelineMarker LoadMarker(IReadOnlyDictionary<string, object?> entry)
    {
        RejectUnknownKeys(entry, "id", "type", "time", "binding", "payload");
        TimelineBindingId? bindingId = null;
        if (TryReadString(entry, "binding", out var rawBinding) && rawBinding is not null)
            bindingId = new TimelineBindingId(rawBinding);
        return new TimelineMarker(
            id: new TimelineMarkerId(ReadString(entry, "id", required: true)!),
            typeId: LookupMarkerTypeId(ReadString(entry, "type", required: true)!),
            time: ReadFloat(entry, "time", required: true),
            bindingId: bindingId,
            payload: ReadPayload(entry));
    }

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
