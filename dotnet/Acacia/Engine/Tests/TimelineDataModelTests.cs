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
        var clip = new TimelineClip(startTime: 1f, duration: 2f);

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
        Assert.Throws<ArgumentException>(() => new TimelineClip(0f, -1f));
        Assert.Throws<ArgumentException>(() => new TimelineClip(float.NaN, 1f));
        Assert.Throws<ArgumentException>(() => new TimelineClip(0f, float.PositiveInfinity));
    }

    [Fact]
    public void TimelineClip_ZeroDuration_IsValid_ForInstantaneousEvents()
    {
        var clip = new TimelineClip(2.5f, 0f);
        Assert.Equal(2.5f, clip.EndTime);
    }

    // ---------------------------------------------------------------------
    // TimelineSignal
    // ---------------------------------------------------------------------

    [Fact]
    public void TimelineSignal_ConstructsWithNameAndOptionalPayload()
    {
        var named = new TimelineSignal(1.5f, "SubtitleStart");
        Assert.Equal("SubtitleStart", named.Name);
        Assert.Equal(string.Empty, named.Payload);

        var withPayload = new TimelineSignal(2f, "DoorOpen", payload: "north");
        Assert.Equal("north", withPayload.Payload);
    }

    [Fact]
    public void TimelineSignal_EmptyOrNonFiniteInput_Throws()
    {
        Assert.Throws<ArgumentException>(() => new TimelineSignal(1f, ""));
        Assert.Throws<ArgumentException>(() => new TimelineSignal(float.NaN, "X"));
    }

    // ---------------------------------------------------------------------
    // TimelineTrack
    // ---------------------------------------------------------------------

    [Fact]
    public void TimelineTrack_AddClip_KeepsClipsSortedByStartTime()
    {
        var track = new TimelineTrack("CameraPos", TrackTypeId.Unbound, ".");
        track.AddClip(new TimelineClip(2f, 1f));
        track.AddClip(new TimelineClip(0f, 1f));
        track.AddClip(new TimelineClip(1f, 1f));

        Assert.Equal(new[] { 0f, 1f, 2f }, track.Clips.Select(c => c.StartTime));
    }

    [Fact]
    public void TimelineTrack_BinderIsNullUntilRegistryResolves()
    {
        var track = new TimelineTrack("Activation", new TrackTypeId(42), "Enemies/Boss");
        Assert.Null(track.Binder);
        Assert.False(track.Muted);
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
        var t = new TimelineTrack("Pos", new TrackTypeId(1), ".");
        t.AddClip(new TimelineClip(0f, 5f));

        var asset = new TimelineAsset(
            duration: 10f,
            tracks: new[] { t },
            signals: new[]
            {
                new TimelineSignal(8f, "End"),
                new TimelineSignal(2f, "Start"),
            },
            groups: new[] { new TrackGroup("Camera", new[] { 0 }) });

        Assert.Equal(10f, asset.Duration);
        Assert.Single(asset.Tracks);
        Assert.Same(t, asset.Tracks[0]);
        Assert.Equal(2, asset.Signals.Count);
        Assert.Equal("Start", asset.Signals[0].Name);
        Assert.Equal("End", asset.Signals[1].Name);
        Assert.Single(asset.Groups);
        Assert.Equal(new[] { 0 }, asset.Groups[0].TrackIndices);
    }

    [Fact]
    public void TimelineAsset_NegativeOrNonFiniteDuration_Throws()
    {
        Assert.Throws<ArgumentException>(() =>
            new TimelineAsset(-1f, Array.Empty<TimelineTrack>()));
        Assert.Throws<ArgumentException>(() =>
            new TimelineAsset(float.PositiveInfinity, Array.Empty<TimelineTrack>()));
    }
}
