using System.Numerics;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Serialization;
using static Acacia.Engine.Timeline.TimelineTomlReaders;

namespace Acacia.Engine.Timeline;

/// <summary>
/// Constructs a <see cref="TimelineDefinition"/> from a pre-deserialized dictionary representation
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
public static partial class TimelineTomlLoader
{
    /// <summary>Construct a <see cref="TimelineDefinition"/> from the deserialized timeline block.</summary>
    public static TimelineDefinition Load(IReadOnlyDictionary<string, object?> timeline)
    {
        ArgumentNullException.ThrowIfNull(timeline);
        RejectUnknownKeys(timeline, "schema", "duration", "bindings", "tracks", "markers", "groups");
        string schema = ReadString(timeline, "schema");
        if (!string.Equals(schema, TimelineDefinition.V1Schema, StringComparison.Ordinal))
            throw new FormatException(
                $"timeline TOML: schema must be '{TimelineDefinition.V1Schema}'");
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
            foreach (var entry in trackEntries)
                tracks.Add(LoadTrack(entry));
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

    private static TimelineTrack LoadTrack(IReadOnlyDictionary<string, object?> entry)
    {
        string typeName = ReadString(entry, "type");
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

        if (TryReadBool(entry, "muted", out bool muted)) track.Muted = muted;
        if (TryReadBool(entry, "locked", out bool locked)) track.Locked = locked;

        return track;
    }

    private static TimelineClip LoadClip(
        string trackTypeName,
        IReadOnlyDictionary<string, object?> trackEntry,
        IReadOnlyDictionary<string, object?> clipEntry)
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
                "TransformPosition" or "TransformScale" =>
                    BuildCurveClip<Vector3>(TimelineTomlReaders.ReadVector3, id, startTime, duration, clipEntry),
                "TransformRotation" =>
                    BuildCurveClip<Quaternion>(TimelineTomlReaders.ReadQuaternion, id, startTime, duration, clipEntry),
                "Transform2DPosition" or "Transform2DScale" =>
                    BuildCurveClip<Vector2>(TimelineTomlReaders.ReadVector2, id, startTime, duration, clipEntry),
                "Transform2DRotation" =>
                    BuildCurveClip<float>(TimelineTomlReaders.ReadFloat, id, startTime, duration, clipEntry),
                "AnimationOverride" =>
                    BuildAnimationOverrideClip(id, startTime, duration, trackEntry, clipEntry),
                "UiProperty" =>
                    BuildUiPropertyClip(id, startTime, duration, trackEntry, clipEntry),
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
                    methodName: ReadString(trackEntry, "method")),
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
            new TimelineBindingId(ReadString(clipEntry, "binding")),
            ParseControlMode(ReadString(clipEntry, "mode")));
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
            new TimelineBindingId(ReadString(clipEntry, "binding")));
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
            new TimelineBindingId(ReadString(clipEntry, "camera")));
    }

    private static TimelineCameraBlendClip BuildCameraBlendClip(
        TimelineClipId id,
        float startTime,
        float duration,
        IReadOnlyDictionary<string, object?> clipEntry)
    {
        var blendCurve = ReadStringOrNull(clipEntry, "blend_curve") is { } rawCurve
            ? ParseEase(rawCurve)
            : Ease.Linear;
        return new TimelineCameraBlendClip(
            id,
            startTime,
            duration,
            new TimelineBindingId(ReadString(clipEntry, "from_camera")),
            new TimelineBindingId(ReadString(clipEntry, "to_camera")),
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
            new TimelineBindingId(ReadString(clipEntry, "binding")));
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
        IReadOnlyDictionary<string, object?> clipEntry)
    {
        RejectUnknownKeys(clipEntry, CurveClipKeys);
        return BuildCurveClip(readKey.Read, id, startTime, duration, clipEntry);
    }

    private static TimelineCurveClip<T> BuildCurveClip<T>(
        CurveValueReader<T> readValue,
        TimelineClipId id,
        float startTime,
        float duration,
        IReadOnlyDictionary<string, object?> clipEntry)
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
        if (!clipEntry.TryGetValue("interpolation", out var raw) || raw is null) return CurveInterpolation.Step;
        if (raw is string name && DataValueReader.TryParseEnum(name, out CurveInterpolation mode)
            && mode == CurveInterpolation.Step)
            return mode;
        throw new FormatException($"timeline TOML: 'interpolation' must be Step for a discrete value (got '{raw}')");
    }

    private static TimelineAnimationOverrideClip BuildAnimationOverrideClip(
        TimelineClipId id,
        float startTime,
        float duration,
        IReadOnlyDictionary<string, object?> trackEntry,
        IReadOnlyDictionary<string, object?> clipEntry)
    {
        var curveClip = BuildCurveClip<float>(TimelineTomlReaders.ReadFloat, id, startTime, duration, clipEntry);
        string parameterName = ReadString(trackEntry, "parameter");
        return new TimelineAnimationOverrideClip(id, startTime, duration, curveClip.Curve, parameterName);
    }

    private static TimelineClip BuildUiPropertyClip(
        TimelineClipId id,
        float startTime,
        float duration,
        IReadOnlyDictionary<string, object?> trackEntry,
        IReadOnlyDictionary<string, object?> clipEntry)
    {
        string elementSelector = ReadString(trackEntry, "element");
        string propertyName = ReadString(trackEntry, "property");
        var keyframes = ReadTableList(clipEntry, "keyframes");
        if (keyframes.Count == 0)
        {
            return new TimelineUiPropertyClip<float>(
                id,
                startTime,
                duration,
                elementSelector,
                propertyName,
                new Curve<float>(Array.Empty<CurveKey<float>>(), ReadInterpolationMode(clipEntry)));
        }

        if (!keyframes[0].TryGetValue("value", out var firstValue) || firstValue is null)
            throw new FormatException("timeline TOML: UiProperty keyframe is missing required key 'value'");

        if (firstValue is System.Collections.IEnumerable enumerable && firstValue is not string)
        {
            int count = 0;
            foreach (var _ in enumerable) count++;
            return count switch
            {
                2 => new TimelineUiPropertyClip<Vector2>(
                    id, startTime, duration, elementSelector, propertyName,
                    BuildCurveClip<Vector2>(TimelineTomlReaders.ReadVector2, id, startTime, duration, clipEntry).Curve),
                3 => new TimelineUiPropertyClip<Vector3>(
                    id, startTime, duration, elementSelector, propertyName,
                    BuildCurveClip<Vector3>(TimelineTomlReaders.ReadVector3, id, startTime, duration, clipEntry).Curve),
                4 when IsUiColorProperty(propertyName) => new TimelineUiPropertyClip<Color>(
                    id, startTime, duration, elementSelector, propertyName,
                    BuildCurveClip<Color>(TimelineTomlReaders.ReadColor, id, startTime, duration, clipEntry).Curve),
                4 => new TimelineUiPropertyClip<Vector4>(
                    id, startTime, duration, elementSelector, propertyName,
                    BuildCurveClip<Vector4>(TimelineTomlReaders.ReadVector4, id, startTime, duration, clipEntry).Curve),
                _ => throw new FormatException(
                    $"timeline TOML: unsupported UiProperty vector length {count} for '{propertyName}'"),
            };
        }

        return new TimelineUiPropertyClip<float>(
            id, startTime, duration, elementSelector, propertyName,
            BuildCurveClip<float>(TimelineTomlReaders.ReadFloat, id, startTime, duration, clipEntry).Curve);
    }

    private static bool IsUiColorProperty(string propertyName) =>
        propertyName.Equals("color", StringComparison.Ordinal)
        || propertyName.EndsWith("-color", StringComparison.Ordinal)
        || propertyName.Contains("color", StringComparison.OrdinalIgnoreCase);

    private static TimelineAudioClip BuildAudioClip(
        TimelineClipId id,
        float startTime,
        float duration,
        IReadOnlyDictionary<string, object?> clipEntry)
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
            payload: ReadPayload(entry));
    }

}
