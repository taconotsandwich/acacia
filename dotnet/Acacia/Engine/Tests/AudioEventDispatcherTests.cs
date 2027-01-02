using System.Buffers.Binary;
using System.Text;
using Acacia.Engine.Audio;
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
        using var callback = Audio.Audio.OnConcurrencyDecision(seen.Add);
        var payload = AudioConcurrencyTests.EncodeConcurrencyPayload(0, 1, byte.MaxValue, 0, 0, 0, "對話");
        var evt = new FfiEngineEvent
        {
            EventId = EngineEventId.AudioConcurrencyDecision,
            Phase = (byte)EngineEventPhase.End,
            SourceId = ulong.MaxValue,
            U320 = 48_000,
            U321 = 12,
        };
        var expected = AudioConcurrencyDecision.DecodeEngineEvent(in evt, payload);
        DispatchSingle(evt, payload);
        Assert.Equal(new[] { expected }, seen);
        callback.Dispose();
        DispatchSingle(evt, Array.Empty<byte>());
        using var next = Audio.Audio.OnConcurrencyDecision(seen.Add);
        AudioEventDispatcher.ResetForPlayExit();
        DispatchSingle(evt, Array.Empty<byte>());
        Assert.Single(seen);
        Assert.Throws<ArgumentNullException>(() => Audio.Audio.OnConcurrencyDecision(null!));
    }

    [Fact]
    public void NoticesRouteToTheRegisteredInstanceAndKeepAudioSampleTiming()
    {
        var dialogue = AssetRef<AudioEventAsset>.From(AssetId.New());
        var instance = new AudioEventInstance(7, dialogue.Id);
        AudioEventDispatcher.Register(instance);
        var seen = new List<string>();
        int thread = System.Environment.CurrentManagedThreadId;
        using var marker = instance.OnMarker(value =>
        {
            Assert.Equal("開頭", value.Name);
            Assert.Equal(0.5, value.Position);
            seen.Add("marker");
        });
        using var beat = AudioClock.OnBeat(value =>
        {
            Assert.Equal(new AudioBeatEvent(4, 2, 1, 96_000), value);
            Assert.Equal(thread, System.Environment.CurrentManagedThreadId);
            seen.Add("beat");
        });
        using var bar = AudioClock.OnBar(value =>
        {
            Assert.Equal(new AudioBarEvent(2, 96_000), value);
            seen.Add("bar");
        });
        using var programmer = Audio.Audio.RegisterProgrammerCallback(dialogue, value =>
        {
            Assert.Same(instance, value);
            seen.Add("programmer");
        });
        DispatchBatch(
            new[]
            {
                (Marker(7, 2, 0.5f), EncodeString("開頭")),
                (
                    new FfiEngineEvent
                    {
                        EventId = EngineEventId.AudioBeat,
                        Phase = (byte)EngineEventPhase.End,
                        F640 = 4,
                        U321 = 2,
                        U320 = 1,
                        U64Aux = 96_000,
                        U322 = 48_000,
                    },
                    Array.Empty<byte>()
                ),
                (
                    new FfiEngineEvent
                    {
                        EventId = EngineEventId.AudioBar,
                        Phase = (byte)EngineEventPhase.End,
                        U321 = 2,
                        U64Aux = 96_000,
                        U322 = 48_000,
                    },
                    Array.Empty<byte>()
                ),
                (
                    new FfiEngineEvent
                    {
                        EventId = EngineEventId.AudioProgrammerRequest,
                        Phase = (byte)EngineEventPhase.End,
                        U320 = 7,
                    },
                    Array.Empty<byte>()
                ),
                (
                    new FfiEngineEvent
                    {
                        EventId = EngineEventId.AudioProgrammerRequest,
                        Phase = (byte)EngineEventPhase.End,
                        U320 = 8,
                    },
                    Array.Empty<byte>()
                ),
            }
        );
        Assert.Equal(new[] { "marker", "beat", "bar", "programmer" }, seen);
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
        DispatchBatch(new[] { (Beat(), Array.Empty<byte>()), (Beat(), Array.Empty<byte>()) });
        Assert.Equal(new[] { "first", "added" }, seen);
        added!.Dispose();
        DispatchSingle(Beat(), Array.Empty<byte>());
        Assert.Equal(2, seen.Count);
    }

    [Fact]
    public void PlayExitInsideACallbackInvalidatesHandlesAndDropsRemainingOldNotices()
    {
        var instance = new AudioEventInstance(7);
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
        DispatchBatch(
            new[]
            {
                (Beat(), Array.Empty<byte>()),
                (Beat(), Array.Empty<byte>()),
                (Marker(7, 0, 0f), EncodeString("cue")),
            }
        );
        Assert.Equal(1, oldHits);
        Assert.Equal(0, newHits);
        Assert.True(instance.IsReleased);
        DispatchSingle(Beat(), Array.Empty<byte>());
        Assert.Equal(1, newHits);
    }

    [Fact]
    public void AReleasedNativeEventInvalidatesItsWrapperAndStopsMarkerDelivery()
    {
        var instance = new AudioEventInstance(7);
        AudioEventDispatcher.Register(instance);
        int hits = 0;
        using var marker = instance.OnMarker(_ => hits++);
        DispatchBatch(
            new[]
            {
                (
                    new FfiEngineEvent
                    {
                        EventId = EngineEventId.AudioEventStopped,
                        Phase = (byte)EngineEventPhase.End,
                        U320 = 7,
                        U321 = 0,
                    },
                    Array.Empty<byte>()
                ),
                (Marker(7, 0, 0f), EncodeString("marker")),
                (
                    new FfiEngineEvent
                    {
                        EventId = EngineEventId.AudioEventStopped,
                        Phase = (byte)EngineEventPhase.End,
                        U320 = 7,
                        U321 = 1,
                    },
                    Array.Empty<byte>()
                ),
                (Marker(7, 0, 0f), EncodeString("marker")),
            }
        );
        Assert.Equal(1, hits);
        Assert.True(instance.IsReleased);
        instance.Dispose();
    }

    [Fact]
    public void StopNoticesReachEachStoppedInstanceOnceAndRunBeforeItsReleaseInvalidatesIt()
    {
        var first = new AudioEventInstance(7);
        var second = new AudioEventInstance(8);
        AudioEventDispatcher.Register(first);
        AudioEventDispatcher.Register(second);
        var seen = new List<(AudioEventInstance Event, bool Released)>();
        using var firstStops = first.OnStopped(stop => seen.Add((stop.Event, stop.Event.LocallyReleased)));
        using var secondStops = second.OnStopped(stop => seen.Add((stop.Event, stop.Event.LocallyReleased)));
        int earlyHits = 0;
        var early = first.OnStopped(_ => earlyHits++);

        DispatchBatch(
            new[]
            {
                (Stopped(7, released: false), Array.Empty<byte>()),
                (Stopped(8, released: true), Array.Empty<byte>()),
            }
        );
        Assert.Equal(new[] { (first, false), (second, false) }, seen);
        Assert.Equal(1, earlyHits);
        Assert.False(first.LocallyReleased);
        Assert.True(second.LocallyReleased);
        Assert.Empty(second.StoppedCallbacks);

        early.Dispose();
        DispatchBatch(
            new[]
            {
                (Stopped(8, released: true), Array.Empty<byte>()),
                (Stopped(7, released: true), Array.Empty<byte>()),
            }
        );
        Assert.Equal(new[] { (first, false), (second, false), (first, false) }, seen);
        Assert.Equal(1, earlyHits);
        Assert.True(first.LocallyReleased);
        Assert.Empty(first.StoppedCallbacks);

        DispatchSingle(Stopped(7, released: true), Array.Empty<byte>());
        Assert.Equal(3, seen.Count);
        Assert.Throws<ObjectDisposedException>(() => first.OnStopped(_ => { }));
        Assert.Throws<ArgumentNullException>(() => new AudioEventInstance(9).OnStopped(null!));
    }

    [Fact]
    public void CallbackFailuresAreContainedAndFatalEngineErrorsStillAbortDispatch()
    {
        int hits = 0;
        using var failing = AudioClock.OnBeat(_ => throw new InvalidOperationException("gameplay failure"));
        using var continuing = AudioClock.OnBeat(_ => hits++);
        DispatchBatch(new[] { (Beat(), Array.Empty<byte>()), (Beat(), Array.Empty<byte>()) });
        Assert.Equal(2, hits);
        AudioEventDispatcher.ResetForPlayExit();
        using var fatal = AudioClock.OnBeat(_ => throw new ScriptDispatchFatalException("fatal engine error"));
        using var after = AudioClock.OnBeat(_ => hits++);
        Assert.Throws<ScriptDispatchFatalException>(() => DispatchSingle(Beat(), Array.Empty<byte>()));
        Assert.Equal(2, hits);
    }

    [Fact]
    public void DevicePermissionOutputAndSubdivisionCallbacksCheckTheirDiscriminants()
    {
        var seen = new List<string>();
        var previousDevice = new AudioDeviceInfo(
            "core:mic",
            AudioBackend.CoreAudio,
            "Mic",
            AudioDeviceKind.Input,
            true,
            1,
            48_000
        );
        using var subdivision = AudioClock.OnSubdivision(value =>
        {
            Assert.Equal(new AudioSubdivisionEvent(Quantization.NextSixteenthNote, 3, 2, 4.75, 12_000), value);
            seen.Add("subdivision");
        });
        using var devices = AudioDevices.OnListChanged(value =>
        {
            Assert.Equal(3u, value.PreviousGeneration);
            Assert.Equal(7u, value.Generation);
            Assert.Single(value.Previous);
            Assert.Equal("core:mic", value.Previous[0].Id);
            seen.Add("devices");
        });
        using var lost = AudioInput.OnDeviceLost(id =>
        {
            Assert.Equal(new AudioInputSessionId(42), id);
            seen.Add("lost");
        });
        using var permission = AudioInput.OnPermissionChanged(value =>
        {
            Assert.Equal(AudioInputPermission.Granted, value);
            seen.Add("permission");
        });
        using var changed = Audio.Audio.OnOutputDeviceChanged(() => seen.Add("changed"));
        using var failed = Audio.Audio.OnOutputDeviceFailed(() => seen.Add("failed"));
        DispatchBatch(
            new[]
            {
                (
                    new FfiEngineEvent
                    {
                        EventId = EngineEventId.AudioSubdivision,
                        Phase = (byte)EngineEventPhase.End,
                        U320 = 9u | (1u << 8),
                        U323 = 3,
                        U321 = 2,
                        F640 = 4.75,
                        U64Aux = 12_000,
                        U322 = 48_000,
                    },
                    Array.Empty<byte>()
                ),
                (
                    new FfiEngineEvent
                    {
                        EventId = EngineEventId.AudioDeviceListChanged,
                        Phase = (byte)EngineEventPhase.End,
                        U64Aux = 3,
                        SubjectU64 = 7,
                        U320 = 1,
                        U321 = 0,
                    },
                    EncodeSingleDevice(previousDevice)
                ),
                (
                    new FfiEngineEvent
                    {
                        EventId = EngineEventId.AudioInputDeviceLost,
                        Phase = (byte)EngineEventPhase.End,
                        SourceId = 42,
                    },
                    Array.Empty<byte>()
                ),
                (
                    new FfiEngineEvent
                    {
                        EventId = EngineEventId.AudioInputPermission,
                        Phase = (byte)EngineEventPhase.End,
                        U320 = 2,
                    },
                    Array.Empty<byte>()
                ),
                (
                    new FfiEngineEvent
                    {
                        EventId = EngineEventId.AudioOutputDeviceChanged,
                        Phase = (byte)EngineEventPhase.End,
                        U320 = 1,
                    },
                    Array.Empty<byte>()
                ),
                (
                    new FfiEngineEvent
                    {
                        EventId = EngineEventId.AudioOutputDeviceFailed,
                        Phase = (byte)EngineEventPhase.End,
                        U320 = 0,
                    },
                    Array.Empty<byte>()
                ),
            }
        );
        Assert.Equal(new[] { "subdivision", "devices", "lost", "permission", "changed", "failed" }, seen);
        Assert.Throws<InvalidOperationException>(() =>
            DispatchSingle(
                new FfiEngineEvent
                {
                    EventId = EngineEventId.AudioInputPermission,
                    Phase = (byte)EngineEventPhase.End,
                    U320 = 4,
                },
                Array.Empty<byte>()
            )
        );
        Assert.Throws<InvalidOperationException>(() =>
            AudioEventDispatcher.DispatchEngineEvent(
                new FfiEngineEvent { EventId = 0x07FF },
                ReadOnlySpan<byte>.Empty,
                AudioEventDispatcher.CurrentGeneration
            )
        );
        Assert.Throws<ArgumentNullException>(() => AudioDevices.OnListChanged(null!));
        Assert.Throws<ArgumentNullException>(() => AudioInput.OnPermissionChanged(null!));
        AudioEventDispatcher.ResetForPlayExit();
        DispatchBatch(
            new[]
            {
                (
                    new FfiEngineEvent
                    {
                        EventId = EngineEventId.AudioDeviceListChanged,
                        Phase = (byte)EngineEventPhase.End,
                    },
                    Array.Empty<byte>()
                ),
                (
                    new FfiEngineEvent
                    {
                        EventId = EngineEventId.AudioInputPermission,
                        Phase = (byte)EngineEventPhase.End,
                        U320 = 3,
                    },
                    Array.Empty<byte>()
                ),
            }
        );
        Assert.Equal(6, seen.Count);
    }

    [Fact]
    public void MusicalGridNoticesPreserveTheKindMultipleAndActualDspTimestamp()
    {
        var seen = new List<AudioSubdivisionEvent>();
        using var subscription = AudioClock.OnSubdivision(seen.Add);
        foreach (
            var grid in new[]
            {
                Quantization.NextDottedEighthNote,
                Quantization.NextTick,
                Quantization.NextBeatMultiple(3),
                Quantization.NextNoteDivision(5),
            }
        )
        {
            DispatchSingle(
                new FfiEngineEvent
                {
                    EventId = EngineEventId.AudioSubdivision,
                    Phase = (byte)EngineEventPhase.End,
                    U320 = (uint)grid.WireKind | ((uint)grid.WireMultiple << 8),
                    U323 = 2,
                    U321 = 4,
                    F640 = 9.75,
                    U64Aux = 468_000,
                    U322 = 48_000,
                },
                Array.Empty<byte>()
            );
            Assert.Equal(new AudioSubdivisionEvent(grid, 2, 4, 9.75, 468_000), seen[^1]);
        }
        Assert.Equal(4, seen.Count);
    }

    [Fact]
    public void SessionTransitionsPreserveOrderAndPlayExitRemovesTheSubscription()
    {
        var states = new List<AudioSessionState>();
        using var subscription = Audio.Audio.OnSessionStateChanged(change => states.Add(change.State));
        DispatchBatch(
            new[]
            {
                (Session(1, 0, 0), Array.Empty<byte>()),
                (Session(2, 0, 0), Array.Empty<byte>()),
                (Session(3, 0, 0), Array.Empty<byte>()),
                (Session(0, 0, 0), Array.Empty<byte>()),
                (Session(4, 0, 0), Array.Empty<byte>()),
                (Session(2, 0, 0), Array.Empty<byte>()),
            }
        );
        Assert.Equal(
            new[]
            {
                AudioSessionState.Interrupted,
                AudioSessionState.ResumeRequired,
                AudioSessionState.Resuming,
                AudioSessionState.Active,
                AudioSessionState.Unavailable,
                AudioSessionState.ResumeRequired,
            },
            states
        );
        AudioEventDispatcher.ResetForPlayExit();
        DispatchBatch(new[] { (Session(0, 0, 0), Array.Empty<byte>()), (Session(1, 0, 0), Array.Empty<byte>()) });
        Assert.Equal(6, states.Count);
    }

    [Fact]
    public void SessionNoticesRetainCauseAndRecoveryResultUntilDispatch()
    {
        var changes = new List<AudioSessionChange>();
        using var subscription = Audio.Audio.OnSessionStateChanged(changes.Add);
        DispatchBatch(
            new[]
            {
                (Session(4, 5, 0), Array.Empty<byte>()),
                (Session(2, 6, 0), Array.Empty<byte>()),
                (Session(3, 6, 1), Array.Empty<byte>()),
                (Session(2, 6, 3), Array.Empty<byte>()),
                (Session(3, 6, 1), Array.Empty<byte>()),
                (Session(0, 6, 2), Array.Empty<byte>()),
                (Session(0, 11, 0), Array.Empty<byte>()),
                (Session(2, 4, 0), Array.Empty<byte>()),
            }
        );
        Assert.Equal(
            new[]
            {
                new AudioSessionChange(
                    AudioSessionState.Unavailable,
                    AudioSessionReason.MediaServicesLost,
                    AudioSessionRecovery.NotAttempted
                ),
                new AudioSessionChange(
                    AudioSessionState.ResumeRequired,
                    AudioSessionReason.MediaServicesReset,
                    AudioSessionRecovery.NotAttempted
                ),
                new AudioSessionChange(
                    AudioSessionState.Resuming,
                    AudioSessionReason.MediaServicesReset,
                    AudioSessionRecovery.Pending
                ),
                new AudioSessionChange(
                    AudioSessionState.ResumeRequired,
                    AudioSessionReason.MediaServicesReset,
                    AudioSessionRecovery.Failed
                ),
                new AudioSessionChange(
                    AudioSessionState.Resuming,
                    AudioSessionReason.MediaServicesReset,
                    AudioSessionRecovery.Pending
                ),
                new AudioSessionChange(
                    AudioSessionState.Active,
                    AudioSessionReason.MediaServicesReset,
                    AudioSessionRecovery.Succeeded
                ),
                new AudioSessionChange(
                    AudioSessionState.Active,
                    AudioSessionReason.RouteChanged,
                    AudioSessionRecovery.NotAttempted
                ),
                new AudioSessionChange(
                    AudioSessionState.ResumeRequired,
                    AudioSessionReason.RouteUnavailable,
                    AudioSessionRecovery.NotAttempted
                ),
            },
            changes
        );
        Assert.Throws<InvalidOperationException>(() => DispatchSingle(Session(0, 256, 0), Array.Empty<byte>()));
        Assert.Throws<InvalidOperationException>(() => DispatchSingle(Session(0, 0, 256), Array.Empty<byte>()));
    }

    [Fact]
    public void BorrowedChildDisposalOnlyUnregistersItsView()
    {
        var child = new AudioEventInstance(19, ownsInstance: false);
        AudioEventDispatcher.Register(child);
        int hits = 0;
        using var callback = child.OnMarker(_ => hits++);
        var marker = Marker(19, 0, 0f);
        var payload = EncodeString("cue");
        DispatchSingle(marker, payload);
        Assert.Equal(1, hits);
        child.Dispose();
        child.Dispose();
        Assert.True(child.IsReleased);
        DispatchSingle(marker, payload);
        Assert.Equal(1, hits);
        Assert.Throws<ObjectDisposedException>(() => child.Child);
        Assert.Throws<ObjectDisposedException>(() => child.Parent);
        Assert.Throws<ObjectDisposedException>(() => child.IsRuntimeOwned);
        var nextView = new AudioEventInstance(19, ownsInstance: false);
        AudioEventDispatcher.Register(nextView);
        using var nextCallback = nextView.OnMarker(_ => hits++);
        DispatchSingle(marker, payload);
        Assert.Equal(2, hits);
        nextView.Dispose();
    }

    [Fact]
    public void ABorrowedLookupOfAnInstanceAScriptHoldsIsThatInstance()
    {
        var owner = new AudioEventInstance(23);
        AudioEventDispatcher.Register(owner);
        var parent = AudioEventDispatcher.GetOrRegisterBorrowed(23);
        Assert.Same(owner, parent);
        Assert.True(parent.OwnsInstance);
        AudioEventDispatcher.Unregister(owner);
    }

    private static FfiEngineEvent Beat() =>
        new()
        {
            EventId = EngineEventId.AudioBeat,
            Phase = (byte)EngineEventPhase.End,
            F640 = 1,
            U321 = 1,
            U320 = 2,
            U64Aux = 24_000,
            U322 = 48_000,
        };

    private static FfiEngineEvent Marker(uint instance, uint index, float position) =>
        new()
        {
            EventId = EngineEventId.AudioMarker,
            Phase = (byte)EngineEventPhase.End,
            U320 = instance,
            U321 = index,
            F320 = position,
        };

    private static FfiEngineEvent Stopped(uint instance, bool released) =>
        new()
        {
            EventId = EngineEventId.AudioEventStopped,
            Phase = (byte)EngineEventPhase.End,
            U320 = instance,
            U321 = released ? 1u : 0u,
        };

    private static FfiEngineEvent Session(uint state, uint reason, uint recovery) =>
        new()
        {
            EventId = EngineEventId.AudioSessionStateChanged,
            Phase = (byte)EngineEventPhase.End,
            U320 = state,
            U321 = reason,
            U322 = recovery,
        };

    private static byte[] EncodeString(string text)
    {
        byte[] utf8 = Encoding.UTF8.GetBytes(text);
        byte[] buf = new byte[4 + utf8.Length];
        BinaryPrimitives.WriteUInt32LittleEndian(buf.AsSpan(0, 4), (uint)utf8.Length);
        utf8.CopyTo(buf, 4);
        return buf;
    }

    private static byte[] EncodeSingleDevice(AudioDeviceInfo info)
    {
        byte[] id = Encoding.UTF8.GetBytes(info.Id);
        byte[] name = Encoding.UTF8.GetBytes(info.Name);
        byte[] buf = new byte[9 + 4 + id.Length + 4 + name.Length];
        buf[0] = (byte)info.Kind;
        buf[1] = info.IsDefault ? (byte)1 : (byte)0;
        buf[2] = (byte)info.Backend;
        BinaryPrimitives.WriteUInt16LittleEndian(buf.AsSpan(3, 2), (ushort)(info.Channels ?? 0));
        BinaryPrimitives.WriteUInt32LittleEndian(buf.AsSpan(5, 4), (uint)(info.SampleRate ?? 0));
        BinaryPrimitives.WriteUInt32LittleEndian(buf.AsSpan(9, 4), (uint)id.Length);
        id.CopyTo(buf, 13);
        int nameOff = 13 + id.Length;
        BinaryPrimitives.WriteUInt32LittleEndian(buf.AsSpan(nameOff, 4), (uint)name.Length);
        name.CopyTo(buf, nameOff + 4);
        return buf;
    }

    private static void DispatchSingle(FfiEngineEvent evt, byte[] payload) =>
        EngineEventDispatcher.DispatchRecord(in evt, payload);

    private static void DispatchBatch((FfiEngineEvent evt, byte[] payload)[] entries)
    {
        var records = new FfiEngineEvent[entries.Length];
        var arena = new List<byte>();
        for (int i = 0; i < entries.Length; i++)
        {
            records[i] = entries[i].evt;
            if (entries[i].payload.Length > 0)
            {
                records[i].PayloadOffset = (uint)arena.Count;
                records[i].PayloadLen = (uint)entries[i].payload.Length;
                arena.AddRange(entries[i].payload);
            }
        }
        EngineEventDispatcher.DispatchBatch(records, arena.ToArray());
    }
}
