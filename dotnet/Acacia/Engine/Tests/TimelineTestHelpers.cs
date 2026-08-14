using Acacia.Engine.Animation;
using Acacia.Engine.Timeline;
using Acacia.Engine.Tweening;

namespace Acacia.Engine.Tests;

internal static class TimelineTestHelpers
{
    internal static TimelineBindingId RootBindingId => new("Root");

    internal static TimelineBindingSlot RootBindingSlot =>
        new(RootBindingId, TimelineBindingKind.Entity, Required: true);

    internal static TimelineBindingSet RootBindings(EntityRef entity = default) =>
        new TimelineBindingSet().BindEntity(RootBindingId, entity);

    internal static TimelineAsset Asset(
        float duration,
        IEnumerable<TimelineTrack>? tracks = null,
        IEnumerable<TimelineMarker>? markers = null,
        IEnumerable<TrackGroup>? groups = null,
        IEnumerable<TimelineBindingSlot>? bindings = null) =>
        new(
            TimelineAsset.V1Schema,
            duration,
            bindings ?? new[] { RootBindingSlot },
            tracks ?? Array.Empty<TimelineTrack>(),
            markers,
            groups);

    internal static TimelineTrack Track(
        string id,
        TrackTypeId typeId,
        string? name = null,
        TimelineBindingId? bindingId = null) =>
        new(new TimelineTrackId(id), name ?? id, typeId, bindingId ?? RootBindingId);

    internal static TimelineClip Clip(string id, float startTime, float duration) =>
        new(new TimelineClipId(id), startTime, duration);

    internal static TimelineActivationClip ActivationClip(string id, float startTime, float duration) =>
        new(new TimelineClipId(id), startTime, duration);

    internal static TimelineMethodCallClip MethodCallClip(
        string id,
        float startTime,
        string componentTypeName,
        string methodName) =>
        new(new TimelineClipId(id), startTime, componentTypeName, methodName);

    internal static TimelineCurveClip<T> CurveClip<T>(
        string id,
        float startTime,
        float duration,
        AnimationCurve<T> curve) =>
        new(new TimelineClipId(id), startTime, duration, curve);

    internal static TimelineAnimationOverrideClip AnimationOverrideClip(
        string id,
        float startTime,
        float duration,
        AnimationCurve<float> curve,
        string parameterName) =>
        new(new TimelineClipId(id), startTime, duration, curve, parameterName);

    internal static TimelineMarker Marker(
        string id,
        float time,
        string payload = "",
        TimelineBindingId? bindingId = null) =>
        new(
            new TimelineMarkerId(id),
            BuiltinMarkerTypeId.Signal.AsHandle(),
            time,
            bindingId,
            string.IsNullOrEmpty(payload)
                ? null
                : new Dictionary<string, string>(StringComparer.Ordinal) { ["value"] = payload });

    internal static TrackGroup Group(string id, string name, IEnumerable<TimelineTrackId> trackIds) =>
        new(new TimelineGroupId(id), name, trackIds);
}
