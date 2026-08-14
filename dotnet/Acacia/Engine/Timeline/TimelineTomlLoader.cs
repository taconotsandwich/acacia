#if ACACIA_EDITOR
using System.Numerics;
using Acacia.Engine.Animation;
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
public static partial class TimelineTomlLoader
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

}
#endif
