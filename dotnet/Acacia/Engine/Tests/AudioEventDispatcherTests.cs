using System.Runtime.InteropServices;
using Xunit;

namespace Acacia.Engine.Tests;

public class AudioEventDispatcherTests : IDisposable
{
    public AudioEventDispatcherTests() => AudioEventDispatcher.ResetForPlayExit();
    public void Dispose() => AudioEventDispatcher.ResetForPlayExit();

    [Fact]
    public void ConcurrencyDecisionsAreCopiedDispatchedAndReleasedWithSubscriptions()
    {
        var seen = new List<AudioConcurrencyDecision>();
        using var callback = Audio.OnConcurrencyDecision(seen.Add);
        var native = new FfiAudioConcurrencyDecision {
            Kind = 0, PlaybackKind = 1, ReplacementKind = byte.MaxValue,
            Owner = ulong.MaxValue, Playback = 12, SampleRate = 48_000, Rule = 0,
        };
        var decision = AudioConcurrencyDecision.FromNative(native, "對話");
        var notice = new FfiAudioNotice { Kind = 12, Index = 5 };
        AudioEventDispatcher.DispatchNative([notice], NoMarker, concurrencyDecision: index => {
            Assert.Equal(5u, index);
            return decision;
        });
        Assert.Equal(new[] { decision }, seen);
        callback.Dispose();
        AudioEventDispatcher.DispatchNative([notice], NoMarker, concurrencyDecision: _ => throw new Exception("Unused payload was read"));
        using var next = Audio.OnConcurrencyDecision(seen.Add);
        AudioEventDispatcher.ResetForPlayExit();
        AudioEventDispatcher.DispatchNative([notice], NoMarker, concurrencyDecision: _ => throw new Exception("Reset subscription survived"));
        Assert.Single(seen);
        Assert.Throws<ArgumentNullException>(() => Audio.OnConcurrencyDecision(null!));
    }

    [Fact]
    public void NoticesRouteToTheRegisteredInstanceAndKeepAudioSampleTiming()
    {
        var instance = new AudioEventInstance(7, "audio/dialogue.acaciadata");
        AudioEventDispatcher.Register(instance);
        var seen = new List<string>();
        int thread = Environment.CurrentManagedThreadId;
        using var marker = instance.OnMarker(value => { Assert.Equal("開頭", value.Name); Assert.Equal(0.5, value.Position); seen.Add("marker"); });
        using var beat = AudioClock.OnBeat(value =>
        {
            Assert.Equal(new AudioBeatEvent(4, 2, 1, 2), value);
            Assert.Equal(thread, Environment.CurrentManagedThreadId);
            seen.Add("beat");
        });
        using var bar = AudioClock.OnBar(value => { Assert.Equal(new AudioBarEvent(2, 2), value); seen.Add("bar"); });
        using var programmer = Audio.RegisterProgrammerCallback("audio/dialogue.acaciadata", value => { Assert.Same(instance, value); seen.Add("programmer"); });
        AudioEventDispatcher.DispatchNative(new FfiAudioNotice[] {
            new() { Kind = 0, Instance = 7, Index = 2, Position = 0.5f },
            new() { Kind = 1, Beat = 4, Bar = 2, Index = 1, DspSample = 96_000, SampleRate = 48_000 },
            new() { Kind = 2, Bar = 2, DspSample = 96_000, SampleRate = 48_000 },
            new() { Kind = 3, Instance = 7 },
            new() { Kind = 3, Instance = 8 },
        }, (id, index) => { Assert.Equal(7u, id); Assert.Equal(2u, index); return "開頭"; });
        Assert.Equal(new[] { "marker", "beat", "bar", "programmer" }, seen);
        Assert.Equal(48, Marshal.SizeOf<FfiAudioNotice>());
        Assert.Equal(24, Marshal.OffsetOf<FfiAudioNotice>(nameof(FfiAudioNotice.DspSample)).ToInt32());
    }

    [Fact]
    public void RemovingAndAddingCallbacksDuringDispatchChangesSubsequentDelivery()
    {
        var seen = new List<string>();
        IDisposable? first = null;
        IDisposable? second = null;
        IDisposable? added = null;
        first = AudioClock.OnBeat(_ =>
        {
            seen.Add("first");
            first!.Dispose();
            second!.Dispose();
            added = AudioClock.OnBeat(_ => seen.Add("added"));
        });
        second = AudioClock.OnBeat(_ => seen.Add("second"));
        AudioEventDispatcher.DispatchNative(new[] { Beat(), Beat() }, NoMarker);
        Assert.Equal(new[] { "first", "added" }, seen);
        added!.Dispose();
        AudioEventDispatcher.DispatchNative(new[] { Beat() }, NoMarker);
        Assert.Equal(2, seen.Count);
    }

    [Fact]
    public void PlayExitInsideACallbackInvalidatesHandlesAndDropsRemainingOldNotices()
    {
        var instance = new AudioEventInstance(7, "audio/event");
        AudioEventDispatcher.Register(instance);
        int oldHits = 0;
        int newHits = 0;
        using var old = AudioClock.OnBeat(_ =>
        {
            oldHits++;
            AudioEventDispatcher.ResetForPlayExit();
            AudioClock.OnBeat(_ => newHits++);
        });
        using var marker = instance.OnMarker(_ => oldHits++);
        AudioEventDispatcher.DispatchNative(new[] { Beat(), Beat(), new FfiAudioNotice { Kind = 0, Instance = 7 } }, NoMarker);
        Assert.Equal(1, oldHits);
        Assert.Equal(0, newHits);
        Assert.True(instance.IsReleased);
        Assert.Throws<ObjectDisposedException>(() => instance.Start());
        Assert.Throws<ObjectDisposedException>(() => instance.OnMarker(_ => { }));
        instance.Dispose();
        old.Dispose();
        AudioEventDispatcher.DispatchNative(new[] { Beat() }, NoMarker);
        Assert.Equal(1, newHits);
    }

    [Fact]
    public void AReleasedNativeEventInvalidatesItsWrapperAndStopsMarkerDelivery()
    {
        var instance = new AudioEventInstance(7);
        AudioEventDispatcher.Register(instance);
        int hits = 0;
        using var marker = instance.OnMarker(_ => hits++);
        AudioEventDispatcher.DispatchNative(new[] {
            new FfiAudioNotice { Kind = 4, Instance = 7, Index = 0 },
            new FfiAudioNotice { Kind = 0, Instance = 7 },
            new FfiAudioNotice { Kind = 4, Instance = 7, Index = 1 },
            new FfiAudioNotice { Kind = 0, Instance = 7 },
        }, (_, _) => "marker");
        Assert.Equal(1, hits);
        Assert.True(instance.IsReleased);
        instance.Dispose();
    }

    [Fact]
    public void CallbackFailuresAreContainedAndFatalEngineErrorsStillAbortDispatch()
    {
        int hits = 0;
        using var failing = AudioClock.OnBeat(_ => throw new InvalidOperationException("gameplay failure"));
        using var continuing = AudioClock.OnBeat(_ => hits++);
        AudioEventDispatcher.DispatchNative(new[] { Beat(), Beat() }, NoMarker);
        Assert.Equal(2, hits);
        AudioEventDispatcher.ResetForPlayExit();
        using var fatal = AudioClock.OnBeat(_ => throw new ScriptDispatchFatalException("fatal engine error"));
        using var after = AudioClock.OnBeat(_ => hits++);
        Assert.Throws<ScriptDispatchFatalException>(() => AudioEventDispatcher.DispatchNative(new[] { Beat() }, NoMarker));
        Assert.Equal(2, hits);
    }

    [Fact]
    public void DeviceClockAndOutputNoticesReachTheirCallbacksAndPlayExitDropsThem()
    {
        var seen = new List<string>();
        using var subdivision = AudioClock.OnSubdivision(value => { Assert.Equal(new AudioSubdivisionEvent(new AudioQuantization(Quantization.NextSixteenthNote), 3, 2, 4.75, 0.25), value); seen.Add("subdivision"); });
        var deviceChange = new AudioDeviceListChange(2, 5, Array.Empty<AudioDeviceInfo>(), Array.Empty<AudioDeviceInfo>());
        using var devices = AudioDevices.OnListChanged(change => { Assert.Same(deviceChange, change); seen.Add("devices"); });
        using var lost = AudioInput.OnDeviceLost(id => { Assert.Equal(new AudioInputSessionId(42), id); seen.Add("lost"); });
        using var permission = AudioInput.OnPermissionChanged(value => { Assert.Equal(AudioInputPermission.Granted, value); seen.Add("permission"); });
        using var changed = Audio.OnOutputDeviceChanged(() => seen.Add("changed"));
        using var failed = Audio.OnOutputDeviceFailed(() => seen.Add("failed"));
        AudioEventDispatcher.DispatchNative(new FfiAudioNotice[] {
            new() { Kind = 5, Instance = 9, Position = 1, Index = 3, Bar = 2, Beat = 4.75, DspSample = 12_000, SampleRate = 48_000 },
            new() { Kind = 6, Index = 7 },
            new() { Kind = 7, InputSession = 42 },
            new() { Kind = 8, Index = 2 },
            new() { Kind = 9 },
            new() { Kind = 10 },
        }, NoMarker, index => { Assert.Equal(7u, index); return deviceChange; });
        Assert.Equal(new[] { "subdivision", "devices", "lost", "permission", "changed", "failed" }, seen);
        Assert.Throws<InvalidOperationException>(() => AudioEventDispatcher.DispatchNative(new FfiAudioNotice[] { new() { Kind = 8, Index = 4 } }, NoMarker));
        Assert.Throws<InvalidOperationException>(() => AudioEventDispatcher.DispatchNative(new FfiAudioNotice[] { new() { Kind = 255 } }, NoMarker));
        Assert.Throws<ArgumentNullException>(() => AudioDevices.OnListChanged(null!));
        Assert.Throws<ArgumentNullException>(() => AudioInput.OnPermissionChanged(null!));
        AudioEventDispatcher.ResetForPlayExit();
        AudioEventDispatcher.DispatchNative(new FfiAudioNotice[] { new() { Kind = 6 }, new() { Kind = 8, Index = 3 } }, NoMarker);
        Assert.Equal(6, seen.Count);
    }

    [Fact]
    public void MusicalGridNoticesPreserveTheKindMultipleAndActualDspTimestamp()
    {
        var seen = new List<AudioSubdivisionEvent>();
        using var subscription = AudioClock.OnSubdivision(seen.Add);
        foreach (var grid in new[] {
            new AudioQuantization(Quantization.NextDottedEighthNote),
            new AudioQuantization(Quantization.NextTick),
            new AudioQuantization(Quantization.NextBeatMultiple, 3),
            new AudioQuantization(Quantization.NextNoteDivision, 5) })
        {
            AudioEventDispatcher.DispatchNative(new FfiAudioNotice[] {
                new() { Kind = 5, Instance = (byte)grid.Kind, Position = grid.Multiple, Index = 2,
                    Bar = 4, Beat = 9.75, DspSample = 468_000, SampleRate = 48_000 }
            }, NoMarker);
            Assert.Equal(new AudioSubdivisionEvent(grid, 2, 4, 9.75, 9.75), seen[^1]);
        }
        Assert.Equal(4, seen.Count);
    }

    [Fact]
    public void SessionTransitionsPreserveOrderAndPlayExitRemovesTheSubscription()
    {
        var states = new List<AudioSessionState>();
        using var subscription = Audio.OnSessionStateChanged(change => states.Add(change.State));
        var notices = new FfiAudioNotice[] {
            new() { Kind = 11, Index = 1 }, new() { Kind = 11, Index = 2 },
            new() { Kind = 11, Index = 3 }, new() { Kind = 11, Index = 0 },
            new() { Kind = 11, Index = 4 }, new() { Kind = 11, Index = 2 },
        };
        AudioEventDispatcher.DispatchNative(notices, NoMarker);
        Assert.Equal(new[] { AudioSessionState.Interrupted, AudioSessionState.ResumeRequired,
            AudioSessionState.Resuming, AudioSessionState.Active,
            AudioSessionState.Unavailable, AudioSessionState.ResumeRequired }, states);
        Assert.Throws<InvalidOperationException>(() => AudioEventDispatcher.DispatchNative(new FfiAudioNotice[] { new() { Kind = 11, Index = 256 } }, NoMarker));
        Assert.Throws<ArgumentNullException>(() => Audio.OnSessionStateChanged(null!));
        AudioEventDispatcher.ResetForPlayExit();
        AudioEventDispatcher.DispatchNative(notices, NoMarker);
        Assert.Equal(6, states.Count);
    }

    private static FfiAudioNotice Beat() => new() { Kind = 1, Beat = 1, Bar = 1, Index = 2, DspSample = 24_000, SampleRate = 48_000 };

    [Fact]
    public void SessionNoticesRetainCauseAndRecoveryResultUntilDispatch()
    {
        var changes = new List<AudioSessionChange>();
        using var subscription = Audio.OnSessionStateChanged(changes.Add);
        AudioEventDispatcher.DispatchNative(new FfiAudioNotice[] {
            new() { Kind = 11, Index = 4, Bar = 5, Instance = 0 },
            new() { Kind = 11, Index = 2, Bar = 6, Instance = 0 },
            new() { Kind = 11, Index = 3, Bar = 6, Instance = 1 },
            new() { Kind = 11, Index = 2, Bar = 6, Instance = 3 },
            new() { Kind = 11, Index = 3, Bar = 6, Instance = 1 },
            new() { Kind = 11, Index = 0, Bar = 6, Instance = 2 },
            new() { Kind = 11, Index = 0, Bar = 11, Instance = 0 },
            new() { Kind = 11, Index = 2, Bar = 4, Instance = 0 },
        }, NoMarker);
        Assert.Equal(new[] {
            new AudioSessionChange(AudioSessionState.Unavailable, AudioSessionReason.MediaServicesLost, AudioSessionRecovery.NotAttempted),
            new AudioSessionChange(AudioSessionState.ResumeRequired, AudioSessionReason.MediaServicesReset, AudioSessionRecovery.NotAttempted),
            new AudioSessionChange(AudioSessionState.Resuming, AudioSessionReason.MediaServicesReset, AudioSessionRecovery.Pending),
            new AudioSessionChange(AudioSessionState.ResumeRequired, AudioSessionReason.MediaServicesReset, AudioSessionRecovery.Failed),
            new AudioSessionChange(AudioSessionState.Resuming, AudioSessionReason.MediaServicesReset, AudioSessionRecovery.Pending),
            new AudioSessionChange(AudioSessionState.Active, AudioSessionReason.MediaServicesReset, AudioSessionRecovery.Succeeded),
            new AudioSessionChange(AudioSessionState.Active, AudioSessionReason.RouteChanged, AudioSessionRecovery.NotAttempted),
            new AudioSessionChange(AudioSessionState.ResumeRequired, AudioSessionReason.RouteUnavailable, AudioSessionRecovery.NotAttempted),
        }, changes);
        Assert.Throws<InvalidOperationException>(() => AudioEventDispatcher.DispatchNative(new FfiAudioNotice[] { new() { Kind = 11, Bar = 256 } }, NoMarker));
        Assert.Throws<InvalidOperationException>(() => AudioEventDispatcher.DispatchNative(new FfiAudioNotice[] { new() { Kind = 11, Instance = 256 } }, NoMarker));
    }
    [Fact]
    public void BorrowedChildDisposalOnlyUnregistersItsView()
    {
        var child = new AudioEventInstance(19, "nested/voice", ownsInstance: false);
        AudioEventDispatcher.Register(child);
        int hits = 0;
        using var callback = child.OnMarker(_ => hits++);
        var marker = new FfiAudioNotice { Kind = 0, Instance = 19 };
        AudioEventDispatcher.DispatchNative(new[] { marker }, (_, _) => "cue");
        Assert.Equal(1, hits);
        child.Dispose();
        child.Dispose();
        Assert.True(child.IsReleased);
        AudioEventDispatcher.DispatchNative(new[] { marker }, (_, _) => "cue");
        Assert.Equal(1, hits);
        Assert.Throws<ObjectDisposedException>(() => child.Child);
        Assert.Throws<ObjectDisposedException>(() => child.Parent);
        Assert.Throws<ObjectDisposedException>(() => child.IsRuntimeOwned);
        var nextView = new AudioEventInstance(19, "nested/voice", ownsInstance: false);
        AudioEventDispatcher.Register(nextView);
        using var nextCallback = nextView.OnMarker(_ => hits++);
        AudioEventDispatcher.DispatchNative(new[] { marker }, (_, _) => "cue");
        Assert.Equal(2, hits);
        nextView.Dispose();
    }
    private static string NoMarker(uint id, uint marker) => throw new InvalidOperationException("unexpected marker lookup");
}
