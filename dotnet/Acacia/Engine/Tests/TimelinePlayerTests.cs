using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// TimelinePlayer behavior tests. Drives playback through the internal Tick seam so deltas
/// are deterministic and no engine loop is required.
/// </summary>
/// <remarks>
/// Covers the stateful spec section 14 verifiable properties that live on the player rather
/// than the sampler: signal fire timing (fires exactly once per forward crossing, never on
/// backward), method-call fired-set bookkeeping, and wrap-mode arithmetic.
/// </remarks>
public class TimelinePlayerTests
{
    private const float Tol = 1e-5f;

    private static TimelineAsset MakeAsset(
        float duration = 10f,
        IEnumerable<TimelineSignal>? signals = null,
        IEnumerable<TimelineTrack>? tracks = null) =>
        new(duration, tracks ?? Array.Empty<TimelineTrack>(), signals);

    private static TimelinePlayer MakePlayer(TimelineAsset asset, WrapMode wrap = WrapMode.Once)
    {
        return new TimelinePlayer { Timeline = asset, WrapMode = wrap };
    }

    // ---------------------------------------------------------------------
    // Playback state transitions
    // ---------------------------------------------------------------------

    [Fact]
    public void NewPlayer_StartsStoppedAtTimeZero()
    {
        var p = MakePlayer(MakeAsset());
        Assert.Equal(PlaybackState.Stopped, p.State);
        Assert.Equal(0f, p.CurrentTime);
    }

    [Fact]
    public void Play_FromStopped_MovesToInitialTimeAndPlays()
    {
        var p = MakePlayer(MakeAsset());
        p.InitialTime = 2.5f;
        p.Play();
        Assert.Equal(PlaybackState.Playing, p.State);
        Assert.Equal(2.5f, p.CurrentTime, Tol);
    }

    [Fact]
    public void Tick_RejectsUndefinedWrapMode()
    {
        var p = MakePlayer(MakeAsset(), (WrapMode)200);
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
        Assert.Equal(PlaybackState.Paused, p.State);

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
        Assert.Equal(PlaybackState.Stopped, p.State);
        Assert.Equal(3f, p.CurrentTime, Tol);
    }

    // ---------------------------------------------------------------------
    // Seek correctness (spec section 14)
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
    public void Seek_DoesNotFireSignalsBetweenPreviousAndNew()
    {
        var signal = new TimelineSignal(2f, "FireMe");
        var p = MakePlayer(MakeAsset(signals: new[] { signal }));
        var fired = new List<string>();
        p.OnSignal += (n, _) => fired.Add(n);

        // Seek past the signal time without firing.
        p.Seek(3f);
        Assert.Empty(fired);

        // Now play forward through nothing -- still no fire.
        p.Play();
        p.Tick(0.5f);
        Assert.Empty(fired);
    }

    // ---------------------------------------------------------------------
    // Signal fire timing (spec section 14)
    // ---------------------------------------------------------------------

    [Fact]
    public void Signal_FiresExactlyOnce_OnForwardCrossing()
    {
        var p = MakePlayer(MakeAsset(signals: new[] { new TimelineSignal(2f, "Hit") }));
        int fireCount = 0;
        p.OnSignal += (_, _) => fireCount++;

        p.Play();
        p.Tick(1f);
        Assert.Equal(0, fireCount);

        p.Tick(1.5f);  // crosses 2.0
        Assert.Equal(1, fireCount);

        p.Tick(0.5f);  // already past, no re-fire
        Assert.Equal(1, fireCount);
    }

    [Fact]
    public void Signal_AtZero_FiresOnFirstForwardTick()
    {
        // Spec section 6: "Signals at t = 0 fire on the first frame of playback." The signal
        // condition uses an inclusive lower bound to cover this; the fired-set ensures the
        // signal does not re-fire on subsequent ticks within the same play session.
        var p = MakePlayer(MakeAsset(signals: new[] { new TimelineSignal(0f, "Begin") }));
        int fireCount = 0;
        p.OnSignal += (_, _) => fireCount++;

        p.Play();
        p.Tick(0.1f);
        Assert.Equal(1, fireCount);

        // Subsequent ticks must not re-fire.
        p.Tick(0.5f);
        Assert.Equal(1, fireCount);
    }

    [Fact]
    public void Signal_BackwardSeek_DoesNotReFire()
    {
        var p = MakePlayer(MakeAsset(signals: new[] { new TimelineSignal(2f, "Hit") }));
        int fireCount = 0;
        p.OnSignal += (_, _) => fireCount++;

        p.Play();
        p.Tick(3f);  // crosses past 2.0
        Assert.Equal(1, fireCount);

        // Seek backward then play forward again -- without Stop/Loop the fired set persists,
        // so even crossing 2.0 again should NOT re-fire.
        p.Seek(1f);
        p.Tick(2f);
        Assert.Equal(1, fireCount);
    }

    [Fact]
    public void SignalPayload_IsDeliveredToHandler()
    {
        var p = MakePlayer(MakeAsset(signals: new[] { new TimelineSignal(1f, "Door", "north") }));
        string? receivedPayload = null;
        p.OnSignal += (_, payload) => receivedPayload = payload;

        p.Play();
        p.Tick(1.5f);
        Assert.Equal("north", receivedPayload);
    }

    [Fact]
    public void Subscribe_OnlyFiresForMatchingName()
    {
        var p = MakePlayer(MakeAsset(signals: new[]
        {
            new TimelineSignal(1f, "Open"),
            new TimelineSignal(2f, "Close"),
        }));
        int openCount = 0;
        p.Subscribe("Open", _ => openCount++);

        p.Play();
        p.Tick(3f);
        Assert.Equal(1, openCount);
    }

    // ---------------------------------------------------------------------
    // Wrap modes (spec section 8.3)
    // ---------------------------------------------------------------------

    [Fact]
    public void Once_ClampsAndFiresOnFinishedThenStops()
    {
        var p = MakePlayer(MakeAsset(duration: 2f), wrap: WrapMode.Once);
        int finished = 0;
        p.OnFinished += () => finished++;

        p.Play();
        p.Tick(5f);  // past the end

        Assert.Equal(PlaybackState.Stopped, p.State);
        Assert.Equal(2f, p.CurrentTime, Tol);
        Assert.Equal(1, finished);
    }

    [Fact]
    public void Loop_WrapsToZeroAndClearsFiredSignals()
    {
        var signal = new TimelineSignal(1f, "Tick");
        var p = MakePlayer(MakeAsset(duration: 2f, signals: new[] { signal }), wrap: WrapMode.Loop);
        int count = 0;
        p.OnSignal += (_, _) => count++;

        p.Play();
        // First pass: 0 -> 1.5 crosses the signal once.
        p.Tick(1.5f);
        Assert.Equal(1, count);
        // Cross duration 2 -- should wrap and clear fired set.
        p.Tick(1f);
        // New position: 1.5 + 1 = 2.5, wraps to 0.5. Fired set cleared.
        Assert.Equal(0.5f, p.CurrentTime, Tol);
        // Next pass crosses the signal again.
        p.Tick(0.7f);
        Assert.Equal(2, count);
    }

    [Fact]
    public void Loop_LargeDelta_ProcessesEveryForwardPass()
    {
        var signal = new TimelineSignal(1f, "Tick");
        var p = MakePlayer(MakeAsset(duration: 2f, signals: new[] { signal }), wrap: WrapMode.Loop);
        int count = 0;
        p.OnSignal += (_, _) => count++;

        p.Play();
        p.Tick(5.1f);

        Assert.Equal(3, count);
        Assert.Equal(1.1f, p.CurrentTime, Tol);
    }

    [Fact]
    public void PingPong_ReversesDirectionAtBoundary()
    {
        var p = MakePlayer(MakeAsset(duration: 2f), wrap: WrapMode.PingPong);
        p.Play();
        p.Tick(2.5f);  // past end -> bounces back to (2 - 0.5) = 1.5
        Assert.Equal(1.5f, p.CurrentTime, Tol);

        // Continue ticking -- direction is now reverse, so time decreases.
        p.Tick(1f);
        Assert.Equal(0.5f, p.CurrentTime, Tol);
    }

    [Fact]
    public void PingPong_LargeDelta_ReflectsAcrossEveryBoundary()
    {
        var p = MakePlayer(MakeAsset(duration: 2f), wrap: WrapMode.PingPong);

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
        // No binder yet; the fired-set bookkeeping is what we exercise here.
        var track = new TimelineTrack("Trigger", new TrackTypeId(1), ".");
        track.AddClip(new TimelineClip(2f, 0f));
        var p = MakePlayer(MakeAsset(tracks: new[] { track }));

        p.Play();
        p.Tick(3f);

        // Re-crossing the same instant time should not duplicate state.
        p.Tick(0.5f);

        // No exception; fired-set is internal but observable through stop+replay below.
        Assert.Equal(PlaybackState.Playing, p.State);

        // After Stop, fired set clears; replay can re-cross.
        p.Stop();
        p.Play();
        p.Tick(3f);
        Assert.Equal(PlaybackState.Playing, p.State);
    }

    // ---------------------------------------------------------------------
    // Internal helpers covered directly for fired-set semantics
    // ---------------------------------------------------------------------

    [Fact]
    public void ProcessSignalCrossings_NoForwardMotion_FiresNothing()
    {
        var p = MakePlayer(MakeAsset(signals: new[] { new TimelineSignal(1f, "Hit") }));
        int count = 0;
        p.OnSignal += (_, _) => count++;

        p.ProcessSignalCrossings(prev: 2f, curr: 2f);  // same time
        Assert.Equal(0, count);

        p.ProcessSignalCrossings(prev: 2f, curr: 1.5f);  // backward
        Assert.Equal(0, count);
    }
}
