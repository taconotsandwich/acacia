using Acacia.Engine.Timeline;
using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Construction / invariant tests for the timeline data model. Behavioral tests for sampling,
/// crossfade math, and playback live alongside <c>TimelineSampler</c> and
/// <c>TimelinePlayer</c> in their own files when those land.
/// </summary>
public class TimelineDataModelTests
{
    // ---------------------------------------------------------------------
    // TimelineClip
    // ---------------------------------------------------------------------

    [Fact]
    public void TimelineClip_DefaultsMatchSpec()
    {
        var clip = Clip("clip", startTime: 1f, duration: 2f);

        Assert.Equal(new TimelineClipId("clip"), clip.Id);
        Assert.Equal(1f, clip.StartTime);
        Assert.Equal(2f, clip.Duration);
        Assert.Equal(3f, clip.EndTime);
        Assert.Equal(1f, clip.SpeedMultiplier);
        Assert.Equal(Ease.Linear, clip.BlendInCurve);
        Assert.Equal(0f, clip.BlendInDuration);
        Assert.Equal(Ease.Linear, clip.BlendOutCurve);
        Assert.Equal(0f, clip.BlendOutDuration);
        Assert.Equal(ClipExtrapolation.None, clip.PreExtrapolation);
        Assert.Equal(ClipExtrapolation.None, clip.PostExtrapolation);
    }

    [Fact]
    public void TimelineClip_NegativeOrNonFiniteTiming_Throws()
    {
        Assert.Throws<ArgumentException>(() => Clip("bad", 0f, -1f));
        Assert.Throws<ArgumentException>(() => Clip("bad", float.NaN, 1f));
        Assert.Throws<ArgumentException>(() => Clip("bad", 0f, float.PositiveInfinity));
    }

    [Fact]
    public void TimelineClip_ZeroDuration_IsValid_ForInstantaneousEvents()
    {
        var clip = Clip("instant", 2.5f, 0f);
        Assert.Equal(2.5f, clip.EndTime);
    }

    // ---------------------------------------------------------------------
    // TimelineMarker
    // ---------------------------------------------------------------------

    [Fact]
    public void TimelineMarker_ConstructsWithIdTypeAndOptionalPayload()
    {
        var named = Marker("SubtitleStart", 1.5f);
        Assert.Equal(new TimelineMarkerId("SubtitleStart"), named.Id);
        Assert.Equal(BuiltinMarkerTypeId.Signal.AsHandle(), named.TypeId);
        Assert.Empty(named.Payload);

        var withPayload = Marker("DoorOpen", 2f, payload: "north");
        Assert.Equal("north", withPayload.Payload["value"]);
    }

    [Fact]
    public void TimelineMarker_EmptyOrNonFiniteInput_Throws()
    {
        Assert.Throws<ArgumentException>(() => Marker("", 1f));
        Assert.Throws<ArgumentException>(() => Marker("X", float.NaN));
    }

    // ---------------------------------------------------------------------
    // TimelineTrack
    // ---------------------------------------------------------------------

    [Fact]
    public void TimelineTrack_AddClip_KeepsClipsSortedByStartTime()
    {
        var track = Track("CameraPos", TrackTypeId.Unbound);
        track.AddClip(Clip("two", 2f, 1f));
        track.AddClip(Clip("zero", 0f, 1f));
        track.AddClip(Clip("one", 1f, 1f));

        Assert.Equal(new[] { 0f, 1f, 2f }, track.Clips.Select(c => c.StartTime));
    }

    [Fact]
    public void TimelineTrack_BinderIsNullUntilRegistryResolves()
    {
        var track = Track("Activation", new TrackTypeId(42), bindingId: new TimelineBindingId("Boss"));
        Assert.Null(track.Binder);
        Assert.False(track.Muted);
        Assert.Equal(new TimelineBindingId("Boss"), track.BindingId);
    }

    [Fact]
    public void TimelineBindingSet_TimeControlBinding_RoundTrips()
    {
        var id = new TimelineBindingId("Clock");
        var player = new TimelinePlayer();
        var bindings = new TimelineBindingSet().BindTimeControl(id, player);

        Assert.True(bindings.HasTimeControl(id));
        Assert.True(bindings.TryGetTimeControl(id, out var timeControl));
        Assert.Same(player, timeControl);
    }

    // ---------------------------------------------------------------------
    // TrackTypeId
    // ---------------------------------------------------------------------

    [Fact]
    public void TrackTypeId_DefaultAndUnboundAgree()
    {
        Assert.True(default(TrackTypeId).IsUnbound);
        Assert.True(TrackTypeId.Unbound.IsUnbound);
        Assert.False(new TrackTypeId(1).IsUnbound);
    }

    // ---------------------------------------------------------------------
    // TimelineAsset
    // ---------------------------------------------------------------------

    [Fact]
    public void TimelineAsset_Construction_ExposesReadOnlyCollections()
    {
        var t = Track("Pos", new TrackTypeId(1));
        t.AddClip(Clip("move", 0f, 5f));

        var asset = Asset(
            duration: 10f,
            tracks: new[] { t },
            markers: new[]
            {
                Marker("End", 8f),
                Marker("Start", 2f),
            },
            groups: new[] { Group("CameraGroup", "Camera", new[] { new TimelineTrackId("Pos") }) });

        Assert.Equal(TimelineAsset.V1Schema, asset.Schema);
        Assert.Equal(new TimelineBindingId("Root"), asset.Bindings[0].Id);
        Assert.Equal(10f, asset.Duration);
        Assert.Single(asset.Tracks);
        Assert.Same(t, asset.Tracks[0]);
        Assert.Equal(2, asset.Markers.Count);
        Assert.Equal(new TimelineMarkerId("Start"), asset.Markers[0].Id);
        Assert.Equal(new TimelineMarkerId("End"), asset.Markers[1].Id);
        Assert.Single(asset.Groups);
        Assert.Equal(new[] { new TimelineTrackId("Pos") }, asset.Groups[0].TrackIds);
    }

    [Fact]
    public void TimelineAsset_NegativeOrNonFiniteDuration_Throws()
    {
        Assert.Throws<ArgumentException>(() =>
            Asset(-1f));
        Assert.Throws<ArgumentException>(() =>
            Asset(float.PositiveInfinity));
    }
}
