using System.Runtime.InteropServices;
using Xunit;

namespace Acacia.Engine.Tests;

public class AudioConcurrencyTests
{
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
