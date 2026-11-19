using System.Runtime.InteropServices;
using Xunit;

namespace Acacia.Engine.Tests;

public class AudioConcurrencyTests
{
    [Fact]
    public void DecisionConversionKeepsIdsOwnerAndTimingAndRejectsInvalidNativeFields()
    {
        var value = new FfiAudioConcurrencyDecision {
            Owner = ulong.MaxValue, DspSample = ulong.MaxValue - 1, SampleRate = 48_000,
            Playback = uint.MaxValue, Replacement = 42, Kind = 1,
            PlaybackKind = 1, ReplacementKind = 0, Scope = 0, Reason = 0, Rule = 1,
        };
        var decision = AudioConcurrencyDecision.FromNative(value, "對話");
        Assert.Equal(new AudioConcurrencyPlayback(AudioConcurrencyPlaybackKind.Voice, uint.MaxValue), decision.Playback);
        Assert.Equal(new AudioConcurrencyPlayback(AudioConcurrencyPlaybackKind.Event, 42), decision.Replacement);
        Assert.Equal(ulong.MaxValue, decision.Owner);
        Assert.Equal(ulong.MaxValue - 1, decision.DspSample);
        Assert.Equal("對話", decision.Name);
        Assert.Equal(40, Marshal.SizeOf<FfiAudioConcurrencyDecision>());
        Assert.Equal(24, Marshal.SizeOf<FfiAudioConcurrencyDiagnostics>());
        for (int field = 0; field < 8; field++)
        {
            var invalid = value;
            switch (field)
            {
                case 0: invalid.Kind = 2; break;
                case 1: invalid.PlaybackKind = 2; break;
                case 2: invalid.ReplacementKind = byte.MaxValue; break;
                case 3: invalid.Scope = 3; break;
                case 4: invalid.Reason = 9; break;
                case 5: invalid.Rule = 7; break;
                case 6: invalid.SampleRate = 0; break;
                default: invalid.Kind = 0; break;
            }
            Assert.Throws<InvalidOperationException>(() => AudioConcurrencyDecision.FromNative(invalid, "x"));
        }
        value.Kind = 0;
        value.ReplacementKind = byte.MaxValue;
        value.Rule = byte.MaxValue;
        decision = AudioConcurrencyDecision.FromNative(value, "unconfigured");
        Assert.Null(decision.Replacement);
        Assert.Null(decision.Rule);
    }

    [Fact]
    public void PlaybackScopeKeepsCopiedUtf8GroupsOwnerAndProtectionAlive()
    {
        string[] names = ["對話", "music"];
        using var scope = new AudioPlayScope(new AudioPlayOptions {
            Concurrency = new AudioConcurrencyOptions { Groups = names, Owner = ulong.MaxValue, Protected = true },
        });
        names[0] = "changed";
        GC.Collect();
        var options = Marshal.PtrToStructure<FfiAudioConcurrencyOptions>(scope.Concurrency);
        Assert.Equal(ulong.MaxValue, options.Owner);
        Assert.Equal(2u, options.GroupCount);
        Assert.Equal((byte)1, options.ProtectFromStealing);
        string[] expected = ["對話", "music"];
        for (int i = 0; i < expected.Length; i++)
        {
            var group = Marshal.PtrToStructure<FfiAudioConcurrencyGroup>(IntPtr.Add(options.Groups, i * Marshal.SizeOf<FfiAudioConcurrencyGroup>()));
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
        foreach (IReadOnlyList<string> groups in new IReadOnlyList<string>[] {
            new[] { "same", "same" }, new[] { " " }, new string[] { null! },
            Enumerable.Range(0, 9).Select(i => i.ToString()).ToArray(),
            new[] { new string('界', 86) },
        })
        {
            var options = new AudioConcurrencyOptions { Groups = groups };
            Assert.ThrowsAny<ArgumentException>(() => new AudioPlayScope(new AudioPlayOptions { Concurrency = options }));
            Assert.ThrowsAny<ArgumentException>(() => Audio.PlayPcmStream(new AudioPcmStreamOptions { Concurrency = options }));
        }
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
            Ducking = new AudioConcurrencyDucking { VolumeScale = 0.5f, Mode = AudioDuckingMode.Priority, AttackSeconds = 0.025f, RecoverySeconds = 0.1f },
        };
        Assert.Equal(32, Marshal.SizeOf<FfiAudioConcurrencySettings>());
        Assert.Equal(16, Marshal.OffsetOf<FfiAudioConcurrencySettings>(nameof(FfiAudioConcurrencySettings.DuckVolumeScale)).ToInt32());
        Assert.Equal(12, Marshal.OffsetOf<FfiAudioConcurrencySettings>(nameof(FfiAudioConcurrencySettings.Rule)).ToInt32());
        Assert.Equal(value, AudioConcurrencySettings.FromNative(value.ToNative()));
        Assert.Equal(1u, new AudioConcurrencySettings().ToNative().MaxCount);
    }

    [Fact]
    public void InvalidSettingsFailBeforeEnteringTheNativeRuntime()
    {
        foreach (var value in new[]
        {
            default(AudioConcurrencySettings),
            new AudioConcurrencySettings { MaxCount = 4097 },
            new AudioConcurrencySettings { Rule = (AudioConcurrencyRule)255 },
            new AudioConcurrencySettings { RetriggerSeconds = float.NaN },
            new AudioConcurrencySettings { RetriggerSeconds = -1 },
            new AudioConcurrencySettings { StealFade = new AudioFade { Seconds = -1 } },
            new AudioConcurrencySettings { Ducking = new AudioConcurrencyDucking { VolumeScale = 1.1f } },
            new AudioConcurrencySettings { Ducking = new AudioConcurrencyDucking { Mode = (AudioDuckingMode)255 } },
            new AudioConcurrencySettings { Ducking = new AudioConcurrencyDucking { AttackSeconds = float.NaN } },
            new AudioConcurrencySettings { Ducking = new AudioConcurrencyDucking { RecoverySeconds = -1 } },
        })
            Assert.Throws<ArgumentOutOfRangeException>(() => Audio.ConfigureConcurrency("dialogue", value));
        Assert.Throws<ArgumentException>(() => Audio.ConfigureConcurrency(" ", new()));
        Assert.Throws<ArgumentOutOfRangeException>(() => Audio.ConfigureConcurrency(new string('界', 86), new()));
    }

    [Fact]
    public void RuntimeErrorsAreReportedThroughManagedControls()
    {
        Assert.Throws<InvalidOperationException>(() => Audio.ConfigureConcurrency("dialogue", new()));
        Assert.Throws<InvalidOperationException>(() => Audio.GetConcurrency("dialogue"));
        Assert.Throws<InvalidOperationException>(() => Audio.RemoveConcurrency("dialogue"));
        var instance = new AudioEventInstance(1);
        Assert.Throws<InvalidOperationException>(() => instance.ConcurrencyOwner);
        Assert.Throws<InvalidOperationException>(() => instance.ConcurrencyOwner = ulong.MaxValue);
    }
}
