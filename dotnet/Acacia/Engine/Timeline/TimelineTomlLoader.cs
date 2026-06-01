using System.Globalization;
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
///   "duration":    double,
///   "tracks":      IReadOnlyList&lt;IReadOnlyDictionary&lt;string, object&gt;&gt; {
///                    "name":    string,
///                    "type":    string,                // matches a TrackTypeDef name from timeline.toml
///                    "target":  string,                // "." / "Child" / "../Sibling" / "A/B/C"
///                    "clips":   IReadOnlyList&lt;IReadOnlyDictionary&lt;string, object&gt;&gt; { ... }
///                  },
///   "signals":     IReadOnlyList&lt;IReadOnlyDictionary&lt;string, object&gt;&gt; { ... },
///   "groups":      IReadOnlyList&lt;IReadOnlyDictionary&lt;string, object&gt;&gt; { ... }
/// }
/// </code>
/// <para>
/// Numeric values may arrive as <c>long</c>, <c>int</c>, <c>double</c>, or <c>float</c>
/// because different TOML deserializers normalize to different types; the loader converts
/// uniformly. Sequences accept either C# arrays or <c>IList</c>.
/// </para>
/// </remarks>
public static class TimelineTomlLoader
{
    /// <summary>Construct a <see cref="TimelineAsset"/> from the deserialized timeline block.</summary>
    public static TimelineAsset Load(IReadOnlyDictionary<string, object?> timeline)
    {
        ArgumentNullException.ThrowIfNull(timeline);
        float duration = ReadFloat(timeline, "duration", required: true);

        var tracks = new List<TimelineTrack>();
        if (TryReadList(timeline, "tracks", out var trackEntries))
        {
            foreach (var entry in trackEntries)
                tracks.Add(LoadTrack(entry));
        }

        var signals = new List<TimelineSignal>();
        if (TryReadList(timeline, "signals", out var sigEntries))
        {
            foreach (var entry in sigEntries)
                signals.Add(LoadSignal(entry));
        }

        var groups = new List<TrackGroup>();
        if (TryReadList(timeline, "groups", out var groupEntries))
        {
            foreach (var entry in groupEntries)
                groups.Add(LoadGroup(entry));
        }

        return new TimelineAsset(duration, tracks, signals, groups);
    }

    // -----------------------------------------------------------------
    // Tracks
    // -----------------------------------------------------------------

    private static TimelineTrack LoadTrack(IReadOnlyDictionary<string, object?> entry)
    {
        string name = ReadString(entry, "name", required: true)!;
        string typeName = ReadString(entry, "type", required: true)!;
        string target = ReadString(entry, "target", required: false) ?? ".";
        TrackTypeId typeId = LookupTrackTypeId(typeName);

        var track = new TimelineTrack(name, typeId, target);
        if (TryReadList(entry, "clips", out var clipEntries))
        {
            foreach (var clipEntry in clipEntries)
                track.AddClip(LoadClip(typeName, entry, clipEntry));
        }

        if (TryReadBool(entry, "muted", out bool muted)) track.Muted = muted;

        return track;
    }

    private static TimelineClip LoadClip(
        string trackTypeName,
        IReadOnlyDictionary<string, object?> trackEntry,
        IReadOnlyDictionary<string, object?> clipEntry)
    {
        float startTime = ReadFloat(clipEntry, "start", required: true);
        float duration = ReadFloat(clipEntry, "duration", required: false, defaultValue: 0f);

        // Custom track type? Defer to the extension registry so plugins can ship their own
        // typed clip subclass without touching this switch. A registered builder also wins
        // over the built-in switch, which lets editor extensions experiment with alternative
        // clip shapes for a known track type.
        TimelineClip clip;
        if (TimelineClipBuilderRegistry.TryGet(trackTypeName, out var custom) && custom is not null)
        {
            clip = custom(startTime, duration, trackEntry, clipEntry);
        }
        else
        {
            clip = trackTypeName switch
            {
                "TransformPosition" or "TransformScale" =>
                    BuildCurveClipVec3(startTime, duration, clipEntry),
                "TransformRotation" =>
                    BuildCurveClipQuat(startTime, duration, clipEntry),
                "AnimationOverride" =>
                    BuildAnimationOverrideClip(startTime, duration, trackEntry, clipEntry),
                "Activation" => new TimelineActivationClip(startTime, duration)
                {
                    ActiveWhenInClip = ReadActivationState(trackEntry, clipEntry),
                },
                "MethodCall" => new TimelineMethodCallClip(
                    startTime,
                    componentTypeName: ReadString(trackEntry, "component", required: true)!,
                    methodName: ReadString(trackEntry, "method", required: true)!),
                "Audio" => BuildAudioClip(startTime, duration, clipEntry),
                _ => new TimelineClip(startTime, duration),
            };
        }

        ApplyClipTimingOptions(clip, clipEntry);
        return clip;
    }

    private static TimelineCurveClip<Vector3> BuildCurveClipVec3(
        float startTime, float duration, IReadOnlyDictionary<string, object?> clipEntry)
    {
        var interp = ReadInterpolationMode(clipEntry);
        var keyframes = ReadList(clipEntry, "keyframes");
        var typed = new List<Keyframe<Vector3>>();
        foreach (var k in keyframes)
        {
            float time = ReadFloat(k, "time", required: true);
            var value = ReadVector3(k, "value");
            typed.Add(new Keyframe<Vector3>(time, value));
        }
        return new TimelineCurveClip<Vector3>(startTime, duration, new AnimationCurve<Vector3>(typed, interp));
    }

    private static TimelineCurveClip<Quaternion> BuildCurveClipQuat(
        float startTime, float duration, IReadOnlyDictionary<string, object?> clipEntry)
    {
        var interp = ReadInterpolationMode(clipEntry);
        var keyframes = ReadList(clipEntry, "keyframes");
        var typed = new List<Keyframe<Quaternion>>();
        foreach (var k in keyframes)
        {
            float time = ReadFloat(k, "time", required: true);
            var value = ReadQuaternion(k, "value");
            typed.Add(new Keyframe<Quaternion>(time, value));
        }
        return new TimelineCurveClip<Quaternion>(startTime, duration, new AnimationCurve<Quaternion>(typed, interp));
    }

    private static TimelineCurveClip<float> BuildCurveClipFloat(
        float startTime, float duration, IReadOnlyDictionary<string, object?> clipEntry)
    {
        var interp = ReadInterpolationMode(clipEntry);
        var keyframes = ReadList(clipEntry, "keyframes");
        var typed = new List<Keyframe<float>>();
        foreach (var k in keyframes)
        {
            float time = ReadFloat(k, "time", required: true);
            float value = ReadFloat(k, "value", required: true);
            typed.Add(new Keyframe<float>(time, value));
        }
        return new TimelineCurveClip<float>(startTime, duration, new AnimationCurve<float>(typed, interp));
    }

    private static TimelineAnimationOverrideClip BuildAnimationOverrideClip(
        float startTime,
        float duration,
        IReadOnlyDictionary<string, object?> trackEntry,
        IReadOnlyDictionary<string, object?> clipEntry)
    {
        var curveClip = BuildCurveClipFloat(startTime, duration, clipEntry);
        string parameterName = ReadString(clipEntry, "parameter", required: false)
                               ?? ReadString(clipEntry, "parameter_name", required: false)
                               ?? ReadString(trackEntry, "parameter", required: false)
                               ?? ReadString(trackEntry, "parameter_name", required: true)!;
        return new TimelineAnimationOverrideClip(startTime, duration, curveClip.Curve, parameterName);
    }

    private static TimelineAudioClip BuildAudioClip(
        float startTime,
        float duration,
        IReadOnlyDictionary<string, object?> clipEntry)
    {
        string? sound = ReadString(clipEntry, "sound", required: false)
                        ?? ReadString(clipEntry, "asset", required: false)
                        ?? ReadString(clipEntry, "asset_id", required: false);
        var clip = new TimelineAudioClip(startTime, duration, ParseAudioRef(sound));
        if (TryReadFloat(clipEntry, "fade_out", out float fadeOut)
            || TryReadFloat(clipEntry, "fade_out_seconds", out fadeOut))
        {
            clip.FadeOutSeconds = fadeOut;
        }
        return clip;
    }

    private static bool ReadActivationState(
        IReadOnlyDictionary<string, object?> trackEntry,
        IReadOnlyDictionary<string, object?> clipEntry)
    {
        if (TryReadBool(clipEntry, "active_when_in_clip", out bool clipValue)) return clipValue;
        if (TryReadBool(trackEntry, "active_when_in_clip", out bool trackValue)) return trackValue;
        return true;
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
    // Signals + groups
    // -----------------------------------------------------------------

    private static TimelineSignal LoadSignal(IReadOnlyDictionary<string, object?> entry) => new(
        time: ReadFloat(entry, "time", required: true),
        name: ReadString(entry, "name", required: true)!,
        payload: ReadString(entry, "payload", required: false) ?? string.Empty);

    private static TrackGroup LoadGroup(IReadOnlyDictionary<string, object?> entry)
    {
        string name = ReadString(entry, "name", required: true)!;
        var indices = new List<int>();
        if (TryReadRawList(entry, "tracks", out var raw))
        {
            foreach (var item in raw)
                indices.Add(ConvertToInt(item, "tracks element"));
        }
        return new TrackGroup(name, indices);
    }

    // -----------------------------------------------------------------
    // Track-type id lookup
    // -----------------------------------------------------------------

    /// <summary>
    /// Map a TOML <c>type = "..."</c> name to the generated <see cref="BuiltinTrackTypeId"/>.
    /// Unknown names fall back to <see cref="TrackTypeId.Unbound"/> so a custom track type
    /// can still be loaded; the registry will reject it at binder resolution if no factory
    /// is registered for the id.
    /// </summary>
    private static TrackTypeId LookupTrackTypeId(string typeName)
    {
        if (Enum.TryParse<BuiltinTrackTypeId>(typeName, ignoreCase: false, out var id))
            return id.AsHandle();
        return TimelineRegistry.TryResolveTrackType(typeName, out var customId)
            ? customId
            : TrackTypeId.Unbound;
    }

    // -----------------------------------------------------------------
    // Primitive readers -- handle the long/int/double/float normalization mismatch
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
        // The spec puts the interpolation under [tracks.clips.curve] but a flatter "interpolation" key is also
        // accepted so an inline schema-derived dict does not need a nested table.
        if (TryReadString(entry, "interpolation", out var s) && s is not null) return ParseInterpolation(s);
        if (entry.TryGetValue("curve", out var rawCurve) && rawCurve is IReadOnlyDictionary<string, object?> curve)
        {
            if (TryReadString(curve, "interpolation", out var cs) && cs is not null) return ParseInterpolation(cs);
        }
        return InterpolationMode.Linear;
    }

    private static InterpolationMode ParseInterpolation(string raw) =>
        Enum.TryParse<InterpolationMode>(raw, ignoreCase: true, out var mode) ? mode : InterpolationMode.Linear;

    private static Ease ParseEase(string raw) =>
        Enum.TryParse<Ease>(raw, ignoreCase: true, out var ease) ? ease : Ease.Linear;

    private static ClipExtrapolation ParseExtrapolation(string raw) =>
        Enum.TryParse<ClipExtrapolation>(raw, ignoreCase: true, out var mode) ? mode : ClipExtrapolation.None;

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
        string s when float.TryParse(s, NumberStyles.Float, CultureInfo.InvariantCulture, out float p) => p,
        _ => throw new FormatException($"timeline TOML: '{field}' cannot be converted to float (got {raw.GetType()})"),
    };

    private static int ConvertToInt(object? raw, string field) => raw switch
    {
        null => throw new FormatException($"timeline TOML: '{field}' is null"),
        int i => i,
        long l => checked((int)l),
        double d => checked((int)d),
        _ => throw new FormatException($"timeline TOML: '{field}' cannot be converted to int (got {raw.GetType()})"),
    };
}
