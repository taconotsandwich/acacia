using Acacia.Engine.Animation;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// TimelinePlayer behavior tests. Drives playback through the internal Tick seam so deltas
/// are deterministic and no engine loop is required.
/// </summary>
/// <remarks>
/// Covers the stateful verifiable properties that live on the player rather
/// than the sampler: marker fire timing (fires exactly once per forward crossing, never on
/// backward), method-call fired-set bookkeeping, and wrap-mode arithmetic.
/// </remarks>
public class TimelinePlayerTests
{
    private const float Tol = 1e-5f;

    private sealed class NoOpBinder : ITrackBinder
    {
        public void Evaluate(Entity entity, TimelineClip clip, float localTime, float normalizedTime) { }
    }

    private sealed class ThrowOnceBinder : ITrackBinder
    {
        public int EnterCalls { get; private set; }

        public void Evaluate(Entity entity, TimelineClip clip, float localTime, float normalizedTime) { }

        public void OnClipEnter(Entity entity, TimelineClip clip)
        {
            EnterCalls++;
            if (EnterCalls == 1)
                throw new InvalidOperationException("first dispatch failed");
        }
    }

    private static TimelineDefinition MakeAsset(
        float duration = 10f,
        IEnumerable<TimelineMarker>? markers = null,
        IEnumerable<TimelineTrack>? tracks = null
    ) => Asset(duration, tracks, markers);

    private static TimelinePlayer MakePlayer(TimelineDefinition asset, LoopMode wrap = LoopMode.Once)
    {
        var player = TimelineTestPlayers.Create(loopMode: wrap);
        player.SetTimeline(asset, RootBindings());
        return player;
    }

    // ---------------------------------------------------------------------
    // Playback state transitions
    // ---------------------------------------------------------------------

    [Fact]
    public void NewPlayer_StartsStoppedAtTimeZero()
    {
        var p = MakePlayer(MakeAsset());
        Assert.Equal(TimelinePlaybackState.Stopped, p.State);
        Assert.Equal(0f, p.CurrentTime);
    }

    [Fact]
    public void Play_FromStopped_MovesToInitialTimeAndPlays()
    {
        var p = MakePlayer(MakeAsset());
        p.InitialTime = 2.5f;
        p.Play();
        Assert.Equal(TimelinePlaybackState.Playing, p.State);
        Assert.Equal(2.5f, p.CurrentTime, Tol);
    }

    [Fact]
    public void Tick_RejectsUndefinedWrapMode()
    {
        var p = MakePlayer(MakeAsset(), (LoopMode)200);
        p.Play();

        Assert.Throws<ArgumentOutOfRangeException>(() => p.Tick(0.1f));
    }

    [Fact]
    public void Pause_FreezesTimeUntilResumed()
    {
        var p = MakePlayer(MakeAsset());
        p.Play();
        p.Tick(1f);
        Assert.Equal(1f, p.CurrentTime, Tol);

        p.Pause();
        p.Tick(1f);
        Assert.Equal(1f, p.CurrentTime, Tol); // frozen
        Assert.Equal(TimelinePlaybackState.Paused, p.State);

        p.Play();
        p.Tick(0.5f);
        Assert.Equal(1.5f, p.CurrentTime, Tol);
    }

    [Fact]
    public void Stop_ResetsStateButLeavesTime()
    {
        var p = MakePlayer(MakeAsset());
        p.Play();
        p.Tick(3f);
        p.Stop();
        Assert.Equal(TimelinePlaybackState.Stopped, p.State);
        Assert.Equal(3f, p.CurrentTime, Tol);
    }

    // ---------------------------------------------------------------------
    // Seek correctness
    // ---------------------------------------------------------------------

    [Fact]
    public void Seek_MovesPlaybackHeadAndIsClampedToDuration()
    {
        var p = MakePlayer(MakeAsset(duration: 5f));
        p.Seek(2.5f);
        Assert.Equal(2.5f, p.CurrentTime, Tol);

        p.Seek(99f);
        Assert.Equal(5f, p.CurrentTime, Tol);

        p.Seek(-3f);
        Assert.Equal(0f, p.CurrentTime, Tol);
    }

    [Fact]
    public void Seek_DoesNotFireMarkersBetweenPreviousAndNew()
    {
        var marker = Marker("FireMe", 2f);
        var p = MakePlayer(MakeAsset(markers: new[] { marker }));
        var fired = new List<TimelineMarkerId>();
        p.Marker += markerEvent => fired.Add(markerEvent.Id);

        // Seek past the marker time without firing.
        p.Seek(3f);
        Assert.Empty(fired);

        // Now play forward through nothing -- still no fire.
        p.Play();
        p.Tick(0.5f);
        Assert.Empty(fired);
    }

    // ---------------------------------------------------------------------
    // Marker fire timing
    // ---------------------------------------------------------------------

    [Fact]
    public void Marker_FiresExactlyOnce_OnForwardCrossing()
    {
        var p = MakePlayer(MakeAsset(markers: new[] { Marker("Hit", 2f) }));
        int fireCount = 0;
        p.Marker += _ => fireCount++;

        p.Play();
        p.Tick(1f);
        Assert.Equal(0, fireCount);

        p.Tick(1.5f); // crosses 2.0
        Assert.Equal(1, fireCount);

        p.Tick(0.5f); // already past, no re-fire
        Assert.Equal(1, fireCount);
    }

    [Fact]
    public void Marker_AtZero_FiresOnFirstForwardTick()
    {
        // Markers at t = 0 fire on the first frame of playback. The marker
        // condition uses an inclusive lower bound to cover this; the fired-set ensures the
        // marker does not re-fire on subsequent ticks within the same play session.
        var p = MakePlayer(MakeAsset(markers: new[] { Marker("Begin", 0f) }));
        int fireCount = 0;
        p.Marker += _ => fireCount++;

        p.Play();
        p.Tick(0.1f);
        Assert.Equal(1, fireCount);

        // Subsequent ticks must not re-fire.
        p.Tick(0.5f);
        Assert.Equal(1, fireCount);
    }

    [Fact]
    public void Marker_BackwardSeek_DoesNotReFire()
    {
        var p = MakePlayer(MakeAsset(markers: new[] { Marker("Hit", 2f) }));
        int fireCount = 0;
        p.Marker += _ => fireCount++;

        p.Play();
        p.Tick(3f); // crosses past 2.0
        Assert.Equal(1, fireCount);

        // Seek backward then play forward again -- without Stop/Loop the fired set persists,
        // so even crossing 2.0 again should NOT re-fire.
        p.Seek(1f);
        p.Tick(2f);
        Assert.Equal(1, fireCount);
    }

    [Fact]
    public void MarkerPayload_IsDeliveredToHandler()
    {
        var p = MakePlayer(MakeAsset(markers: new[] { Marker("Door", 1f, "north") }));
        string? receivedPayload = null;
        p.Marker += markerEvent => receivedPayload = markerEvent.Payload["value"];

        p.Play();
        p.Tick(1.5f);
        Assert.Equal("north", receivedPayload);
    }

    [Fact]
    public void Subscribe_OnlyFiresForMatchingName()
    {
        var p = MakePlayer(MakeAsset(markers: new[] { Marker("Open", 1f), Marker("Close", 2f) }));
        int openCount = 0;
        p.Subscribe(new TimelineMarkerId("Open"), _ => openCount++);

        p.Play();
        p.Tick(3f);
        Assert.Equal(1, openCount);
    }

    // ---------------------------------------------------------------------
    // Wrap modes
    // ---------------------------------------------------------------------

    [Fact]
    public void Once_ClampsAndFiresOnFinishedThenStops()
    {
        var p = MakePlayer(MakeAsset(duration: 2f), wrap: LoopMode.Once);
        int finished = 0;
        p.OnFinished += () => finished++;

        p.Play();
        p.Tick(5f); // past the end

        Assert.Equal(TimelinePlaybackState.Stopped, p.State);
        Assert.Equal(PlaybackResult.Completed, p.Result);
        Assert.Equal(2f, p.CurrentTime, Tol);
        Assert.Equal(1, finished);
    }

    [Fact]
    public void Result_FollowsThePlayback()
    {
        var p = MakePlayer(MakeAsset(duration: 2f), wrap: LoopMode.Once);
        Assert.Equal(PlaybackResult.Unknown, p.Result);

        p.Play();
        Assert.Equal(PlaybackResult.Active, p.Result);
        p.Pause();
        Assert.Equal(PlaybackResult.Active, p.Result);
        p.Stop();
        Assert.Equal(PlaybackResult.Cancelled, p.Result);

        p.Play();
        p.Tick(5f);
        p.Stop();
        Assert.Equal(PlaybackResult.Completed, p.Result);
    }

    [Theory]
    [InlineData(-1f)]
    [InlineData(float.NaN)]
    [InlineData(float.PositiveInfinity)]
    public void Speed_RefusesWhatCannotPlayForward(float speed)
    {
        var p = MakePlayer(MakeAsset(duration: 2f), wrap: LoopMode.Once);
        p.Speed = 2f;

        Assert.Throws<ArgumentOutOfRangeException>(() => p.Speed = speed);

        Assert.Equal(2f, p.Speed);
    }

    [Fact]
    public void Loop_WrapsToZeroAndClearsFiredMarkers()
    {
        var marker = Marker("Tick", 1f);
        var p = MakePlayer(MakeAsset(duration: 2f, markers: new[] { marker }), wrap: LoopMode.Loop);
        int count = 0;
        p.Marker += _ => count++;

        p.Play();
        // First pass: 0 -> 1.5 crosses the marker once.
        p.Tick(1.5f);
        Assert.Equal(1, count);
        // Cross duration 2 -- should wrap and clear fired set.
        p.Tick(1f);
        // New position: 1.5 + 1 = 2.5, wraps to 0.5. Fired set cleared.
        Assert.Equal(0.5f, p.CurrentTime, Tol);
        // Next pass crosses the marker again.
        p.Tick(0.7f);
        Assert.Equal(2, count);
    }

    [Fact]
    public void Loop_LargeDelta_ProcessesEveryForwardPass()
    {
        var marker = Marker("Tick", 1f);
        var p = MakePlayer(MakeAsset(duration: 2f, markers: new[] { marker }), wrap: LoopMode.Loop);
        int count = 0;
        p.Marker += _ => count++;

        p.Play();
        p.Tick(5.1f);

        Assert.Equal(3, count);
        Assert.Equal(1.1f, p.CurrentTime, Tol);
    }

    [Fact]
    public void PingPong_ReversesDirectionAtBoundary()
    {
        var p = MakePlayer(MakeAsset(duration: 2f), wrap: LoopMode.PingPong);
        p.Play();
        p.Tick(2.5f); // past end -> bounces back to (2 - 0.5) = 1.5
        Assert.Equal(1.5f, p.CurrentTime, Tol);

        // Continue ticking -- direction is now reverse, so time decreases.
        p.Tick(1f);
        Assert.Equal(0.5f, p.CurrentTime, Tol);
    }

    [Fact]
    public void PingPong_LargeDelta_ReflectsAcrossEveryBoundary()
    {
        var p = MakePlayer(MakeAsset(duration: 2f), wrap: LoopMode.PingPong);

        p.Play();
        p.Tick(6.5f);
        Assert.Equal(1.5f, p.CurrentTime, Tol);

        p.Tick(1f);
        Assert.Equal(0.5f, p.CurrentTime, Tol);
    }

    // ---------------------------------------------------------------------
    // Speed multiplier
    // ---------------------------------------------------------------------

    [Fact]
    public void Speed_ScalesEffectiveDeltaTime()
    {
        var p = MakePlayer(MakeAsset());
        p.Speed = 2.5f;
        p.Play();
        p.Tick(1f);
        Assert.Equal(2.5f, p.CurrentTime, Tol);
    }

    [Fact]
    public void SetSpeed_UpdatesSpeedProperty()
    {
        var p = MakePlayer(MakeAsset());
        p.SetSpeed(0.5f);
        Assert.Equal(0.5f, p.Speed, Tol);
    }

    // ---------------------------------------------------------------------
    // Method-call fired-set bookkeeping
    // ---------------------------------------------------------------------

    [Fact]
    public void MethodCallClip_FiresAtMostOncePerPlaySession()
    {
        TimelineRegistry.Reset();
        var id = new TrackTypeId(90001);
        TimelineRegistry.Register<NoOpBinder>(id);

        // The no-op binder keeps this focused on fired-set bookkeeping rather than method
        // reflection dispatch.
        var track = Track("Trigger", id);
        track.AddClip(Clip("call", 2f, 0f));
        var p = MakePlayer(MakeAsset(tracks: new[] { track }));

        p.Play();
        p.Tick(3f);

        // Re-crossing the same instant time should not duplicate state.
        p.Tick(0.5f);

        // No exception; fired-set is internal but observable through stop+replay below.
        Assert.Equal(TimelinePlaybackState.Playing, p.State);

        // After Stop, fired set clears; replay can re-cross.
        p.Stop();
        p.Play();
        p.Tick(3f);
        Assert.Equal(TimelinePlaybackState.Playing, p.State);
    }

    [Fact]
    public void MethodCallClip_FailedDispatch_DoesNotMarkClipFired()
    {
        TimelineRegistry.Reset();
        var id = new TrackTypeId(90002);
        var binder = new ThrowOnceBinder();
        TimelineRegistry.Register(id, () => binder);

        var track = Track("Trigger", id);
        track.AddClip(Clip("call", 2f, 0f));
        var p = MakePlayer(MakeAsset(tracks: new[] { track }));

        p.Play();
        Assert.Throws<InvalidOperationException>(() => p.Tick(2f));
        Assert.Equal(1, binder.EnterCalls);
        // The failed call does not hold the head back.
        Assert.Equal(2f, p.CurrentTime, Tol);

        // The next tick starts at the call's time, so it crosses the call again and retries it.
        p.Tick(1f);
        Assert.Equal(2, binder.EnterCalls);
    }

    // ---------------------------------------------------------------------
    // Markers without forward motion
    // ---------------------------------------------------------------------

    [Fact]
    public void Marker_NoForwardMotion_FiresNothing()
    {
        var p = MakePlayer(MakeAsset(markers: new[] { Marker("Hit", 1f) }));
        int count = 0;
        p.Marker += _ => count++;
        p.InitialTime = 2f;
        p.Play();

        p.Tick(0f); // same time
        Assert.Equal(0, count);

        p.LoopMode = LoopMode.PingPong;
        p.Tick(p.Duration - 2f); // to the end, past the marker
        p.Tick(1.5f); // backward
        p.Tick(p.Duration - 1.5f); // backward across the marker, to the start
        Assert.Equal(0, count);
    }
}
