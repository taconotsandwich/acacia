using System.Runtime.InteropServices;
using Acacia.Engine.Audio;
using Xunit;

namespace Acacia.Engine.Tests;

public class AudioGranularTests
{
    [Fact]
    public void GranularOptionsRoundTripAndValidateBeforeNativeCalls()
    {
        var options = new AudioGranularOptions
        {
            GrainPitch = -2,
            PlaybackRate = 0,
            PanSpread = 0.5f,
            Envelope = AudioGrainEnvelope.Sine,
        };
        Assert.Equal(options, AudioGranularOptions.From(options.ToNative()));
        Assert.Equal(56, Marshal.SizeOf<FfiAudioGranularOptions>());
        Assert.Equal(24, Marshal.SizeOf<FfiAudioGranularStatus>());
        var voice = new AudioVoice(42);
        foreach (
            var invalid in new[]
            {
                options with
                {
                    MaxGrains = 0,
                },
                options with
                {
                    MaxGrains = 1025,
                },
                options with
                {
                    GrainSeconds = float.NaN,
                },
                options with
                {
                    GrainSeconds = 0,
                },
                options with
                {
                    GrainsPerSecond = 1001,
                },
                options with
                {
                    PlaybackRate = float.PositiveInfinity,
                },
                options with
                {
                    Envelope = (AudioGrainEnvelope)4,
                },
                options with
                {
                    Probability = -1,
                },
            }
        )
            Assert.Throws<ArgumentOutOfRangeException>(() => voice.Granular = invalid);
        Assert.Throws<ArgumentOutOfRangeException>(() => voice.SeekGranular(double.NaN));
        Assert.Throws<ArgumentOutOfRangeException>(() => voice.SeekGranular(0, -1));
    }

    [Fact]
    public void GranularControlsRequireAnAudioWorld()
    {
        var voice = new AudioVoice(42);
        Assert.Throws<InvalidOperationException>(() => voice.Granular);
        Assert.Throws<InvalidOperationException>(() => voice.GranularStatus);
        Assert.Throws<InvalidOperationException>(() => voice.Granular = new AudioGranularOptions());
        Assert.Throws<InvalidOperationException>(() => voice.SeekGranular(0.1));
    }
}
