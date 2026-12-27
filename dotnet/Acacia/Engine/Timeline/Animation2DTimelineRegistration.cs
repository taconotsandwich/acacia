#nullable enable
using System.Runtime.CompilerServices;
using Acacia.Engine.Animation2D;
using Acacia.Engine.Curves;
using Acacia.Engine.Mathematics;
using static Acacia.Engine.Timeline.TimelineTomlReaders;

namespace Acacia.Engine.Timeline;

/// <summary>
/// Registers the four 2D skeletal animation timeline track types when both
/// <c>acacia-animation2d</c> and <c>acacia-timeline</c> packages are compiled.
/// </summary>
internal static class Animation2DTimelineRegistration
{
    internal static readonly TrackTypeId Animator2DTrackId = new(0x4132_0001u);
    internal static readonly TrackTypeId Animator2DSkinId = new(0x4132_0002u);
    internal static readonly TrackTypeId Animator2DSlotId = new(0x4132_0003u);
    internal static readonly TrackTypeId AnimationOverride2DId = new(0x4132_0004u);

#pragma warning disable CA2255
    [ModuleInitializer]
#pragma warning restore CA2255
    internal static void Register()
    {
        TimelineRegistry.RegisterTrack<TimelineAnimator2DTrackClip, Animator2DTrackBinder>(
            "Animator2DTrack",
            Animator2DTrackId,
            ReadTrackClip
        );
        TimelineRegistry.RegisterTrack<TimelineAnimator2DSkinClip, Animator2DSkinBinder>(
            "Animator2DSkin",
            Animator2DSkinId,
            ReadSkinClip
        );
        TimelineRegistry.RegisterTrack<TimelineAnimator2DSlotClip, Animator2DSlotBinder>(
            "Animator2DSlot",
            Animator2DSlotId,
            ReadSlotClip
        );
        TimelineRegistry.RegisterTrack<TimelineAnimationOverride2DClip, AnimationOverride2DBinder>(
            "AnimationOverride2D",
            AnimationOverride2DId,
            ReadOverride2DClip
        );
    }

    private static TimelineAnimator2DTrackClip ReadTrackClip(
        TimelineClipId id,
        float startTime,
        float duration,
        IReadOnlyDictionary<string, object?> trackEntry,
        IReadOnlyDictionary<string, object?> clipEntry
    )
    {
        _ = trackEntry;
        var clipRef = ReadOptionalAssetRef<AnimationClip2DAsset>(clipEntry, "clip");
        int track = clipEntry.ContainsKey("track") ? ReadInt32(clipEntry, "track") : 0;
        if (track < 0)
            throw new FormatException($"timeline TOML: 'track' must not be negative (got {track})");
        bool looped = ReadBoolOrDefault(clipEntry, "looped", false);
        var mixBlend = ParseMixBlend(ReadStringOrNull(clipEntry, "mix_blend"));
        float speed = ReadFloatOrDefault(clipEntry, "speed", 1f);
        float fadeIn = ReadFloatOrDefault(clipEntry, "fade_in", 0f);
        float fadeOut = ReadFloatOrDefault(clipEntry, "fade_out", 0f);
        if (!float.IsFinite(speed) || speed < 0f)
            throw new FormatException("timeline TOML: 'speed' must be finite and >= 0");
        if (!float.IsFinite(fadeIn) || fadeIn < 0f || !float.IsFinite(fadeOut) || fadeOut < 0f)
            throw new FormatException("timeline TOML: fade durations must be finite and >= 0");
        return new TimelineAnimator2DTrackClip(
            id,
            startTime,
            duration,
            clipRef,
            track,
            looped,
            mixBlend,
            speed,
            fadeIn,
            fadeOut
        );
    }

    private static TimelineAnimator2DSkinClip ReadSkinClip(
        TimelineClipId id,
        float startTime,
        float duration,
        IReadOnlyDictionary<string, object?> trackEntry,
        IReadOnlyDictionary<string, object?> clipEntry
    )
    {
        _ = trackEntry;
        var skinRef = ReadOptionalAssetRef<Skin2DAsset>(clipEntry, "skin");
        return new TimelineAnimator2DSkinClip(id, startTime, duration, skinRef);
    }

    private static TimelineAnimator2DSlotClip ReadSlotClip(
        TimelineClipId id,
        float startTime,
        float duration,
        IReadOnlyDictionary<string, object?> trackEntry,
        IReadOnlyDictionary<string, object?> clipEntry
    )
    {
        _ = trackEntry;
        string slot = ReadString(clipEntry, "slot");
        string? rawAttachment = ReadStringOrNull(clipEntry, "attachment");
        string? attachment = string.IsNullOrEmpty(rawAttachment) ? null : rawAttachment;
        Color? tint = clipEntry.ContainsKey("tint") ? ReadColor(clipEntry, "tint") : null;
        return new TimelineAnimator2DSlotClip(id, startTime, duration, slot, attachment, tint);
    }

    private static TimelineAnimationOverride2DClip ReadOverride2DClip(
        TimelineClipId id,
        float startTime,
        float duration,
        IReadOnlyDictionary<string, object?> trackEntry,
        IReadOnlyDictionary<string, object?> clipEntry
    )
    {
        string parameter = ReadStringOrNull(clipEntry, "parameter") ?? ReadString(trackEntry, "parameter");
        CurveInterpolation interpolation = ReadInterpolationMode(clipEntry);
        var keyframes = new List<CurveKey<float>>();
        if (TryReadTableList(clipEntry, "keyframes", out var rows))
        {
            foreach (var row in rows)
                keyframes.Add(new CurveKey<float>(ReadFloat(row, "time"), ReadFloat(row, "value")));
        }
        return new TimelineAnimationOverride2DClip(
            id,
            startTime,
            duration,
            new Curve<float>(keyframes, interpolation),
            parameter
        );
    }

    private static AssetRef<T> ReadOptionalAssetRef<T>(IReadOnlyDictionary<string, object?> entry, string key)
        where T : Asset
    {
        string? raw = ReadStringOrNull(entry, key);
        if (string.IsNullOrWhiteSpace(raw))
            return AssetRef<T>.Empty;
        return Guid.TryParse(raw.Trim(), out Guid parsed) ? AssetRef<T>.From(parsed) : AssetRef<T>.Empty;
    }

    private static TrackMixBlend ParseMixBlend(string? raw) =>
        raw switch
        {
            null or "" or "Replace" => TrackMixBlend.Replace,
            "Setup" => TrackMixBlend.Setup,
            "First" => TrackMixBlend.First,
            "Add" => TrackMixBlend.Add,
            _ => throw new FormatException($"timeline TOML: unknown TrackMixBlend '{raw}'"),
        };
}
