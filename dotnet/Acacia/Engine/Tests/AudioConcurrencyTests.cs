using System.Runtime.InteropServices;
using Acacia.Engine.Audio;
using Xunit;

namespace Acacia.Engine.Tests;

public class AudioConcurrencyTests
{
    internal static byte[] EncodeConcurrencyPayload(
        byte kind,
        byte playbackKind,
        byte replacementKind,
        byte scope,
        byte reason,
        byte rule,
        string name
    )
    {
        byte[] nameBytes = System.Text.Encoding.UTF8.GetBytes(name);
        byte[] buf = new byte[6 + 4 + nameBytes.Length];
        buf[0] = kind;
        buf[1] = playbackKind;
        buf[2] = replacementKind;
        buf[3] = scope;
        buf[4] = reason;
        buf[5] = rule;
        System.Buffers.Binary.BinaryPrimitives.WriteUInt32LittleEndian(buf.AsSpan(6, 4), (uint)nameBytes.Length);
        nameBytes.CopyTo(buf, 10);
        return buf;
    }

    [Fact]
    public void DecisionConversionKeepsIdsOwnerAndTimingAndRejectsInvalidNativeFields()
    {
        var evt = new FfiEngineEvent
        {
            EventId = EngineEventId.AudioConcurrencyDecision,
            Phase = (byte)EngineEventPhase.End,
            SourceId = ulong.MaxValue,
            U64Aux = ulong.MaxValue - 1,
            U320 = 48_000,
            U321 = uint.MaxValue,
            U322 = 42,
        };
        var payload = EncodeConcurrencyPayload(1, 1, 0, 0, 0, 1, "對話");
        var decision = AudioConcurrencyDecision.DecodeEngineEvent(in evt, payload);
        Assert.Equal(new AudioConcurrencyPlayback.Voice(new AudioVoiceId(uint.MaxValue)), decision.Playback);
        Assert.Equal(new AudioConcurrencyPlayback.Event(new AudioEventId(42)), decision.Replacement);
        Assert.Equal(new AudioOwnerId(ulong.MaxValue), decision.Owner);
        Assert.Equal(ulong.MaxValue - 1, decision.DspSample);
        Assert.Equal("對話", decision.Name);
        Assert.Equal(24, Marshal.SizeOf<FfiAudioConcurrencyDiagnostics>());
        for (int field = 0; field < 8; field++)
        {
            var badEvt = evt;
            byte k = 1,
                pk = 1,
                rk = 0,
                sc = 0,
                rs = 0,
                rl = 1;
            switch (field)
            {
                case 0:
                    k = 2;
                    break;
                case 1:
                    pk = 2;
                    break;
                case 2:
                    rk = byte.MaxValue;
                    break;
                case 3:
                    sc = 3;
                    break;
                case 4:
                    rs = 9;
                    break;
                case 5:
                    rl = 7;
                    break;
                case 6:
                    badEvt.U320 = 0;
                    break;
                default:
                    k = 0;
                    break;
            }
            byte[] badPayload = EncodeConcurrencyPayload(k, pk, rk, sc, rs, rl, "x");
            Assert.Throws<InvalidOperationException>(() =>
                AudioConcurrencyDecision.DecodeEngineEvent(in badEvt, badPayload)
            );
        }
        byte[] unconfiguredPayload = EncodeConcurrencyPayload(0, 1, byte.MaxValue, 0, 0, byte.MaxValue, "unconfigured");
        decision = AudioConcurrencyDecision.DecodeEngineEvent(in evt, unconfiguredPayload);
        Assert.Null(decision.Replacement);
        Assert.Null(decision.Rule);
    }

    [Fact]
    public void PlaybackScopeKeepsCopiedUtf8GroupsOwnerAndProtectionAlive()
    {
        string[] names = ["對話", "music"];
        using var scope = new AudioPlayScope(
            new AudioPlayOptions
            {
                Concurrency = new AudioConcurrencyOptions
                {
                    Groups = names,
                    Owner = new AudioOwnerId(ulong.MaxValue),
                    Protected = true,
                },
            }
        );
        names[0] = "changed";
        GC.Collect();
        var options = Marshal.PtrToStructure<FfiAudioConcurrencyOptions>(scope.Concurrency);
        Assert.Equal(ulong.MaxValue, options.Owner);
        Assert.Equal(2u, options.GroupCount);
        Assert.Equal((byte)1, options.ProtectFromStealing);
        string[] expected = ["對話", "music"];
        for (int i = 0; i < expected.Length; i++)
        {
            var group = Marshal.PtrToStructure<FfiAudioConcurrencyGroup>(
                IntPtr.Add(options.Groups, i * Marshal.SizeOf<FfiAudioConcurrencyGroup>())
            );
            byte[] bytes = new byte[checked((int)group.Length)];
            Marshal.Copy(group.Name, bytes, 0, bytes.Length);
            Assert.Equal(expected[i], System.Text.Encoding.UTF8.GetString(bytes));
        }
        Assert.Equal(16, Marshal.SizeOf<FfiAudioConcurrencyGroup>());
        Assert.Equal(24, Marshal.SizeOf<FfiAudioConcurrencyOptions>());
        Assert.Equal(24, Marshal.SizeOf<FfiAudioPcmStreamOptions>());
        scope.Dispose();
        Assert.Equal(IntPtr.Zero, scope.Concurrency);
    }

    [Fact]
    public void InvalidPlaybackGroupsAreRejectedBeforeNativeCalls()
    {
        foreach (
            (IReadOnlyList<string> groups, string message) in new (IReadOnlyList<string>, string)[]
            {
                (new[] { "same", "same" }, "duplicate concurrency group"),
                (new[] { " " }, "concurrency names need 1 to 256 UTF-8 bytes"),
                (
                    Enumerable.Range(0, 9).Select(i => i.ToString()).ToArray(),
                    "at most eight concurrency groups are supported"
                ),
                (new[] { new string('界', 86) }, "concurrency names need 1 to 256 UTF-8 bytes"),
            }
        )
        {
            var options = new AudioConcurrencyOptions { Groups = groups };
            Assert.Equal(
                $"invalid audio parameter concurrency: {message}",
                AudioExceptionTests
                    .Refused<AudioError.InvalidParameter>(() =>
                        new AudioPlayScope(new AudioPlayOptions { Concurrency = options })
                    )
                    .Message
            );
            AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
                Audio.Audio.PlayPcmStream(new AudioPcmStreamOptions { Concurrency = options })
            );
        }
        var unnamed = new AudioConcurrencyOptions { Groups = new string[] { null! } };
        Assert.ThrowsAny<ArgumentException>(() => new AudioPlayScope(new AudioPlayOptions { Concurrency = unnamed }));
        Assert.ThrowsAny<ArgumentException>(() =>
            Audio.Audio.PlayPcmStream(new AudioPcmStreamOptions { Concurrency = unnamed })
        );
    }

    [Fact]
    public void SettingsRoundtripKeepsNativeLayoutAndFadePrecision()
    {
        var value = new AudioConcurrencySettings
        {
            MaxCount = 12,
            Rule = AudioConcurrencyRule.StopFarthestThenOldest,
            LimitToOwner = true,
            RetriggerSeconds = 0.125f,
            StealFade = AudioFade.SCurve(0.000125f),
            Ducking = new AudioConcurrencyDucking
            {
                VolumeScale = 0.5f,
                Mode = AudioDuckingMode.Priority,
                AttackSeconds = 0.025f,
                RecoverySeconds = 0.1f,
            },
        };
        Assert.Equal(32, Marshal.SizeOf<FfiAudioConcurrencySettings>());
        Assert.Equal(
            16,
            Marshal.OffsetOf<FfiAudioConcurrencySettings>(nameof(FfiAudioConcurrencySettings.DuckVolumeScale)).ToInt32()
        );
        Assert.Equal(
            12,
            Marshal.OffsetOf<FfiAudioConcurrencySettings>(nameof(FfiAudioConcurrencySettings.Rule)).ToInt32()
        );
        Assert.Equal(value, AudioConcurrencySettings.FromNative(value.ToNative()));
        Assert.Equal(1u, new AudioConcurrencySettings().ToNative().MaxCount);
    }

    [Fact]
    public void InvalidSettingsFailBeforeEnteringTheNativeRuntime()
    {
        foreach (
            (AudioConcurrencySettings value, string message) in new (AudioConcurrencySettings, string)[]
            {
                (new() { MaxCount = 0 }, "concurrency count must be between 1 and 4096"),
                (new() { MaxCount = 4097 }, "concurrency count must be between 1 and 4096"),
                (new() { RetriggerSeconds = float.NaN }, "concurrency retrigger time must be finite and non-negative"),
                (new() { RetriggerSeconds = -1 }, "concurrency retrigger time must be finite and non-negative"),
                (
                    new() { Ducking = new AudioConcurrencyDucking { VolumeScale = 1.1f } },
                    "ducking needs gain in 0..1 and finite non-negative fade times"
                ),
                (
                    new() { Ducking = new AudioConcurrencyDucking { AttackSeconds = float.NaN } },
                    "ducking needs gain in 0..1 and finite non-negative fade times"
                ),
                (
                    new() { Ducking = new AudioConcurrencyDucking { RecoverySeconds = -1 } },
                    "ducking needs gain in 0..1 and finite non-negative fade times"
                ),
            }
        )
            Assert.Equal(
                $"invalid audio parameter concurrency: {message}",
                AudioExceptionTests
                    .Refused<AudioError.InvalidParameter>(() => Audio.Audio.ConfigureConcurrency("dialogue", value))
                    .Message
            );
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            Audio.Audio.ConfigureConcurrency(
                "dialogue",
                new AudioConcurrencySettings { StealFade = new AudioFade { Seconds = -1 } }
            )
        );
        foreach (
            var value in new[]
            {
                new AudioConcurrencySettings { Rule = (AudioConcurrencyRule)255 },
                new AudioConcurrencySettings { Ducking = new AudioConcurrencyDucking { Mode = (AudioDuckingMode)255 } },
            }
        )
            Assert.Throws<ArgumentOutOfRangeException>(() => Audio.Audio.ConfigureConcurrency("dialogue", value));
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() => Audio.Audio.ConfigureConcurrency(" ", new()));
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            Audio.Audio.ConfigureConcurrency(new string('界', 86), new())
        );
    }

    [Fact]
    public void RuntimeErrorsAreReportedThroughManagedControls()
    {
        Assert.Throws<InvalidOperationException>(() => Audio.Audio.ConfigureConcurrency("dialogue", new()));
        Assert.Throws<InvalidOperationException>(() => Audio.Audio.GetConcurrency("dialogue"));
        Assert.Throws<InvalidOperationException>(() => Audio.Audio.RemoveConcurrency("dialogue"));
        var instance = new AudioEventInstance(1);
        Assert.Throws<InvalidOperationException>(() => instance.ConcurrencyOwner);
        Assert.Throws<InvalidOperationException>(() => instance.ConcurrencyOwner = new AudioOwnerId(ulong.MaxValue));
    }
}
