using System.Numerics;
using Acacia.Engine.Audio;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Curves;
using Acacia.Engine.Mathematics;
using static Acacia.Engine.Timeline.TimelineTomlReaders;

namespace Acacia.Engine.Timeline;

/// <summary>
/// Constructs a <see cref="TimelineDefinition"/> from a pre-deserialized dictionary representation
/// of the inline TOML schema. The caller is responsible for parsing the TOML
/// string itself (engine deserializers hand over already-typed maps).
/// </summary>
/// <remarks>
/// <para>
/// Expected input shape:
/// </para>
/// <code>
/// {
///   "schema":      "acacia.timeline",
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
internal static partial class TimelineTomlLoader
{
    /// <summary>Construct a <see cref="TimelineDefinition"/> from the deserialized timeline block.</summary>
    public static TimelineDefinition Load(IReadOnlyDictionary<string, object?> timeline)
    {
        ArgumentNullException.ThrowIfNull(timeline);
        RejectUnknownKeys(timeline, "schema", "duration", "bindings", "tracks", "markers", "groups");
        string schema = ReadString(timeline, "schema");
        if (!string.Equals(schema, TimelineDefinition.SchemaId, StringComparison.Ordinal))
            throw new FormatException($"timeline TOML: schema must be '{TimelineDefinition.SchemaId}'");
        float duration = ReadFloat(timeline, "duration");

        var bindings = new List<TimelineBindingSlot>();
        if (TryReadTableList(timeline, "bindings", out var bindingEntries))
        {
            foreach (var entry in bindingEntries)
                bindings.Add(LoadBinding(entry));
        }

        var tracks = new List<TimelineTrack>();
        if (TryReadTableList(timeline, "tracks", out var trackEntries))
        {
            for (int i = 0; i < trackEntries.Count; i++)
                tracks.Add(LoadTrack(trackEntries[i], i));
        }

        var markers = new List<TimelineMarker>();
        if (TryReadTableList(timeline, "markers", out var markerEntries))
        {
            foreach (var entry in markerEntries)
                markers.Add(LoadMarker(entry));
        }

        var groups = new List<TrackGroup>();
        if (TryReadTableList(timeline, "groups", out var groupEntries))
        {
            foreach (var entry in groupEntries)
                groups.Add(LoadGroup(entry));
        }

        return new TimelineDefinition(schema, duration, bindings, tracks, markers, groups);
    }

    private static TimelineBindingSlot LoadBinding(IReadOnlyDictionary<string, object?> entry)
    {
        RejectUnknownKeys(entry, "id", "kind", "required");
        var id = new TimelineBindingId(ReadString(entry, "id"));
        var kind = ParseBindingKind(ReadString(entry, "kind"));
        bool required = ReadBoolOrDefault(entry, "required", true);
        return new TimelineBindingSlot(id, kind, required);
    }

    // -----------------------------------------------------------------
    // Tracks
    // -----------------------------------------------------------------

    private static TimelineTrack LoadTrack(IReadOnlyDictionary<string, object?> entry, int trackIndex)
    {
        string typeName = ReadString(entry, "type");
        if (string.Equals(typeName, "UiProperty", StringComparison.Ordinal))
            throw new FormatException(FormatRetiredUIPropertyDiagnostic(entry, trackIndex));
        if (IsBuiltinTrackTypeName(typeName))
            RejectUnknownKeys(entry, BuiltinTrackKeys(typeName));
        else
            TimelineClipBuilderRegistry.ValidateTrack(typeName, entry);
        var id = new TimelineTrackId(ReadString(entry, "id"));
        string name = ReadString(entry, "name");
        var bindingId = new TimelineBindingId(ReadString(entry, "binding"));
        TrackTypeId typeId = LookupTrackTypeId(typeName);

        var track = new TimelineTrack(id, name, typeId, bindingId);
        if (TryReadTableList(entry, "clips", out var clipEntries))
        {
            foreach (var clipEntry in clipEntries)
                track.AddClip(LoadClip(typeName, entry, clipEntry));
        }

        if (TryReadBool(entry, "muted", out bool muted))
            track.Muted = muted;
        if (TryReadBool(entry, "locked", out bool locked))
            track.Locked = locked;

        return track;
    }

    private static TimelineClip LoadClip(
        string trackTypeName,
        IReadOnlyDictionary<string, object?> trackEntry,
        IReadOnlyDictionary<string, object?> clipEntry
    )
    {
        float startTime = ReadFloat(clipEntry, "start");
        float duration = ReadFloatOrDefault(clipEntry, "duration", 0f);
        var id = new TimelineClipId(ReadString(clipEntry, "id"));
        if (IsBuiltinTrackTypeName(trackTypeName))
            RejectUnknownKeys(clipEntry, BuiltinClipKeys(trackTypeName));

        TimelineClip clip;
        if (IsBuiltinTrackTypeName(trackTypeName))
        {
            clip = trackTypeName switch
            {
                "Transform3DPosition" or "Transform3DScale" => BuildCurveClip<Vector3>(
                    TimelineTomlReaders.ReadVector3,
                    id,
                    startTime,
                    duration,
                    clipEntry
                ),
                "Transform3DRotation" => BuildCurveClip<Quaternion>(
                    TimelineTomlReaders.ReadQuaternion,
                    id,
                    startTime,
                    duration,
                    clipEntry
                ),
                "Transform2DPosition" or "Transform2DScale" => BuildCurveClip<Vector2>(
                    TimelineTomlReaders.ReadVector2,
                    id,
                    startTime,
                    duration,
                    clipEntry
                ),
                "Transform2DRotation" => BuildCurveClip<float>(
                    TimelineTomlReaders.ReadFloat,
                    id,
                    startTime,
                    duration,
                    clipEntry
                ),
                "AnimationOverride" => BuildAnimationOverrideClip(id, startTime, duration, trackEntry, clipEntry),
                "Activation" => BuildActivationClip(id, startTime, duration, trackEntry, clipEntry),
                "Control" => BuildControlClip(id, startTime, duration, clipEntry),
                "NestedTimeline" => BuildNestedTimelineClip(id, startTime, duration, clipEntry),
                "CameraCut" => BuildCameraCutClip(id, startTime, duration, clipEntry),
                "CameraBlend" => BuildCameraBlendClip(id, startTime, duration, clipEntry),
                "Playable" => BuildPlayableClip(id, startTime, duration, clipEntry),
                "MethodCall" => new TimelineMethodCallClip(
                    id,
                    startTime,
                    componentTypeName: ReadString(trackEntry, "component"),
                    methodName: ReadString(trackEntry, "method")
                ),
                "Audio" => BuildAudioClip(id, startTime, duration, clipEntry),
                _ => throw new InvalidOperationException(
                    $"timeline TOML: built-in track type '{trackTypeName}' has no clip builder"
                ),
            };
        }
        else if (TimelineClipBuilderRegistry.TryGet(trackTypeName, out var custom) && custom is not null)
        {
            clip = custom(id, startTime, duration, trackEntry, clipEntry);
        }
        else
        {
            throw new FormatException(
                $"timeline TOML: track type '{trackTypeName}' requires a registered clip builder"
            );
        }

        ApplyClipTimingOptions(clip, clipEntry);
        return clip;
    }

    private static TimelineControlClip BuildControlClip(
        TimelineClipId id,
        float startTime,
        float duration,
        IReadOnlyDictionary<string, object?> clipEntry
    )
    {
        return new TimelineControlClip(
            id,
            startTime,
            duration,
            new TimelineBindingId(ReadString(clipEntry, "binding")),
            ParseControlMode(ReadString(clipEntry, "mode"))
        );
    }

    private static TimelineNestedTimelineClip BuildNestedTimelineClip(
        TimelineClipId id,
        float startTime,
        float duration,
        IReadOnlyDictionary<string, object?> clipEntry
    )
    {
        return new TimelineNestedTimelineClip(
            id,
            startTime,
            duration,
            new TimelineBindingId(ReadString(clipEntry, "binding"))
        );
    }

    private static TimelineCameraCutClip BuildCameraCutClip(
        TimelineClipId id,
        float startTime,
        float duration,
        IReadOnlyDictionary<string, object?> clipEntry
    )
    {
        return new TimelineCameraCutClip(
            id,
            startTime,
            duration,
            new TimelineBindingId(ReadString(clipEntry, "camera"))
        );
    }

    private static TimelineCameraBlendClip BuildCameraBlendClip(
        TimelineClipId id,
        float startTime,
        float duration,
        IReadOnlyDictionary<string, object?> clipEntry
    )
    {
        var blendCurve = ReadStringOrNull(clipEntry, "blend_curve") is { } rawCurve ? ParseEase(rawCurve) : Ease.Linear;
        return new TimelineCameraBlendClip(
            id,
            startTime,
            duration,
            new TimelineBindingId(ReadString(clipEntry, "from_camera")),
            new TimelineBindingId(ReadString(clipEntry, "to_camera")),
            blendCurve
        );
    }

    private static TimelinePlayableClip BuildPlayableClip(
        TimelineClipId id,
        float startTime,
        float duration,
        IReadOnlyDictionary<string, object?> clipEntry
    )
    {
        return new TimelinePlayableClip(
            id,
            startTime,
            duration,
            new TimelineBindingId(ReadString(clipEntry, "binding"))
        );
    }

    internal delegate T CurveValueReader<T>(IReadOnlyDictionary<string, object?> entry, string key);

    private static readonly Dictionary<Type, Delegate> CurveValueReaders = new()
    {
        [typeof(float)] = (CurveValueReader<float>)TimelineTomlReaders.ReadFloat,
        [typeof(Vector2)] = (CurveValueReader<Vector2>)TimelineTomlReaders.ReadVector2,
        [typeof(Vector3)] = (CurveValueReader<Vector3>)TimelineTomlReaders.ReadVector3,
        [typeof(Vector4)] = (CurveValueReader<Vector4>)TimelineTomlReaders.ReadVector4,
        [typeof(Quaternion)] = (CurveValueReader<Quaternion>)TimelineTomlReaders.ReadQuaternion,
        [typeof(Color)] = (CurveValueReader<Color>)TimelineTomlReaders.ReadColor,
        [typeof(bool)] = (CurveValueReader<bool>)TimelineTomlReaders.ReadBool,
        [typeof(int)] = (CurveValueReader<int>)TimelineTomlReaders.ReadInt32,
    };

    /// <summary>The keyframe reader built in for <typeparamref name="T"/>, or null when there is none.</summary>
    internal static TimelineKeyReader<T>? BuiltInKeyReader<T>() =>
        CurveValueReaders.TryGetValue(typeof(T), out var read) ? new((CurveValueReader<T>)read) : null;

    internal static void ValidatePropertyTrack(IReadOnlyDictionary<string, object?> entry) =>
        RejectUnknownKeys(entry, TrackKeys);

    /// <summary>
    /// Clip builder of a property track: the same keys and keyframe shape as a built-in curve
    /// track, with values read by <paramref name="readKey"/>.
    /// </summary>
    internal static TimelineClip BuildPropertyClip<T>(
        TimelineKeyReader<T> readKey,
        TimelineClipId id,
        float startTime,
        float duration,
        IReadOnlyDictionary<string, object?> clipEntry
    )
    {
        RejectUnknownKeys(clipEntry, CurveClipKeys);
        return BuildCurveClip(readKey.Read, id, startTime, duration, clipEntry);
    }

    private static TimelineCurveClip<T> BuildCurveClip<T>(
        CurveValueReader<T> readValue,
        TimelineClipId id,
        float startTime,
        float duration,
        IReadOnlyDictionary<string, object?> clipEntry
    )
    {
        CurveInterpolation interpolation = TimelineCurveClip<T>.IsDiscreteValue
            ? ReadDiscreteInterpolation(clipEntry)
            : ReadInterpolationMode(clipEntry);
        var keyframes = new List<CurveKey<T>>();
        foreach (var keyframe in ReadTableList(clipEntry, "keyframes"))
        {
            RejectUnknownKeys(keyframe, "time", "value");
            keyframes.Add(new CurveKey<T>(ReadFloat(keyframe, "time"), readValue(keyframe, "value")));
        }
        return new TimelineCurveClip<T>(id, startTime, duration, new Curve<T>(keyframes, interpolation));
    }

    // A discrete value only steps, so its clips may leave the mode out.
    private static CurveInterpolation ReadDiscreteInterpolation(IReadOnlyDictionary<string, object?> clipEntry)
    {
        if (!clipEntry.TryGetValue("interpolation", out var raw) || raw is null)
            return CurveInterpolation.Step;
        if (
            raw is string name
            && DataValueReader.TryParseEnum(name, out CurveInterpolation mode)
            && mode == CurveInterpolation.Step
        )
            return mode;
        throw new FormatException($"timeline TOML: 'interpolation' must be Step for a discrete value (got '{raw}')");
    }

    private static TimelineAnimationOverrideClip BuildAnimationOverrideClip(
        TimelineClipId id,
        float startTime,
        float duration,
        IReadOnlyDictionary<string, object?> trackEntry,
        IReadOnlyDictionary<string, object?> clipEntry
    )
    {
        var curveClip = BuildCurveClip<float>(TimelineTomlReaders.ReadFloat, id, startTime, duration, clipEntry);
        string parameterName = ReadString(trackEntry, "parameter");
        return new TimelineAnimationOverrideClip(id, startTime, duration, curveClip.Curve, parameterName);
    }

    private static string FormatRetiredUIPropertyDiagnostic(IReadOnlyDictionary<string, object?> entry, int trackIndex)
    {
        string? trackId =
            entry.TryGetValue("id", out var rawTrackId) && rawTrackId is string tid && !string.IsNullOrWhiteSpace(tid)
                ? tid.Trim()
                : null;
        if (TryReadTableList(entry, "clips", out var clipEntries) && clipEntries.Count > 0)
        {
            var clipSites = new string[clipEntries.Count];
            for (int i = 0; i < clipEntries.Count; i++)
            {
                string site = $"tracks[{trackIndex}].clips[{i}]";
                string? clipId =
                    clipEntries[i].TryGetValue("id", out var rawClipId)
                    && rawClipId is string cid
                    && !string.IsNullOrWhiteSpace(cid)
                        ? cid.Trim()
                        : null;
                clipSites[i] = clipId is not null ? $"clip '{clipId}' ({site})" : site;
            }
            string joined = string.Join(", ", clipSites);
            string detail = trackId is not null ? $"track '{trackId}', {joined}" : joined;
            return $"TimelineAsset: {detail}: UiProperty clips were removed. Animate the element in CSS.";
        }
        string emptyDetail = trackId is not null
            ? $"track '{trackId}' (tracks[{trackIndex}])"
            : $"tracks[{trackIndex}]";
        return $"TimelineAsset: {emptyDetail}: empty track; "
            + "UiProperty tracks were removed. Animate the element in CSS.";
    }

    private static TimelineAudioClip BuildAudioClip(
        TimelineClipId id,
        float startTime,
        float duration,
        IReadOnlyDictionary<string, object?> clipEntry
    )
    {
        string sound = ReadString(clipEntry, "sound");
        var clip = new TimelineAudioClip(id, startTime, duration, ParseAssetRef<AudioClipAsset>(sound, "sound"));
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
        IReadOnlyDictionary<string, object?> clipEntry
    )
    {
        return new TimelineActivationClip(id, startTime, duration)
        {
            ActiveWhenInClip = TryReadBool(clipEntry, "active_when_in_clip", out bool clipValue) ? clipValue : true,
        };
    }

    private static void ApplyClipTimingOptions(TimelineClip clip, IReadOnlyDictionary<string, object?> entry)
    {
        if (TryReadFloat(entry, "speed", out float speed))
            clip.SpeedMultiplier = speed;
        if (TryReadFloat(entry, "blend_in", out float bin))
            clip.BlendInDuration = bin;
        if (TryReadFloat(entry, "blend_out", out float bout))
            clip.BlendOutDuration = bout;
        if (ReadStringOrNull(entry, "blend_in_curve") is { } bic)
            clip.BlendInCurve = ParseEase(bic);
        if (ReadStringOrNull(entry, "blend_out_curve") is { } boc)
            clip.BlendOutCurve = ParseEase(boc);
        if (ReadStringOrNull(entry, "pre_extrapolation") is { } pre)
            clip.PreExtrapolation = ParseExtrapolation(pre);
        if (ReadStringOrNull(entry, "post_extrapolation") is { } post)
            clip.PostExtrapolation = ParseExtrapolation(post);
    }

    // -----------------------------------------------------------------
    // Markers + groups
    // -----------------------------------------------------------------

    private static TimelineMarker LoadMarker(IReadOnlyDictionary<string, object?> entry)
    {
        RejectUnknownKeys(entry, "id", "type", "time", "binding", "payload");
        TimelineBindingId? bindingId = null;
        if (ReadStringOrNull(entry, "binding") is { } rawBinding)
            bindingId = new TimelineBindingId(rawBinding);
        return new TimelineMarker(
            id: new TimelineMarkerId(ReadString(entry, "id")),
            typeId: LookupMarkerTypeId(ReadString(entry, "type")),
            time: ReadFloat(entry, "time"),
            bindingId: bindingId,
            payload: ReadPayload(entry)
        );
    }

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
                        $"timeline TOML: tracks element must be a track id string (got {item?.GetType()})"
                    );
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
        if (!string.IsNullOrWhiteSpace(typeName) && TimelineRegistry.TryResolveTrackType(typeName, out var customId))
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
        if (!string.IsNullOrWhiteSpace(typeName) && TimelineRegistry.TryResolveMarkerType(typeName, out var customId))
            return customId;
        throw new FormatException($"timeline TOML: unknown marker type '{typeName}'");
    }

    private static void RejectUnknownKeys(IReadOnlyDictionary<string, object?> entry, params string[] allowedKeys)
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
            "Transform3DPosition"
            or "Transform3DRotation"
            or "Transform3DScale"
            or "AnimationOverride"
            or "Transform2DPosition"
            or "Transform2DRotation"
            or "Transform2DScale" => CurveClipKeys,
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
        TimelineRegistry.TryBuiltInTypeName<BuiltinTrackTypeId>(typeName, out _);

    // -----------------------------------------------------------------
    // Primitive readers -- handle TOML numeric type normalization without accepting strings.
    // -----------------------------------------------------------------

    private static bool TryReadRawList(
        IReadOnlyDictionary<string, object?> entry,
        string key,
        out IReadOnlyList<object?> items
    )
    {
        if (entry.TryGetValue(key, out var raw) && raw is System.Collections.IEnumerable enumerable)
        {
            var list = new List<object?>();
            foreach (var element in enumerable)
                list.Add(element);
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
            $"timeline TOML: payload must be an inline table with string values (got {raw.GetType()})"
        );
    }

    private static void AddPayloadValue(Dictionary<string, string> payload, string key, object? value)
    {
        if (value is not string text)
            throw new FormatException(
                $"timeline TOML: payload key '{key}' must be a string value (got {value?.GetType()})"
            );
        payload[key] = text;
    }

    private static Ease ParseEase(string raw) =>
        Ease.TryFromName(raw, out Ease ease) ? ease : throw new FormatException($"timeline TOML: unknown ease '{raw}'");

    // Every curve mode loads; the validator refuses the ones a clip's time cannot express.
    private static CurveExtrapolation ParseExtrapolation(string raw) =>
        DataValueReader.TryParseEnum(raw, out CurveExtrapolation mode)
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
    internal static AssetRef<T> ParseAssetRef<T>(string raw, string field)
        where T : Asset
    {
        if (string.IsNullOrEmpty(raw))
            return AssetRef<T>.Empty;
        return AssetRef<T>.TryParse(raw, out var parsed)
            ? parsed
            : throw new FormatException($"timeline TOML: invalid {field} asset id '{raw}'");
    }
}
