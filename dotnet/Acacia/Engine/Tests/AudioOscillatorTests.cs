using System.Numerics;
using Acacia.Engine.Audio;
using Xunit;

namespace Acacia.Engine.Tests;

public class AudioOscillatorTests
{
    [Fact]
    public void InvalidOscillatorsAreRejectedBeforeNativeCalls()
    {
        var voice = new AudioVoice(42);
        foreach (
            AudioOscillatorOptions options in new[]
            {
                new AudioOscillatorOptions { Frequency = 0 },
                new AudioOscillatorOptions { Frequency = -1 },
                new AudioOscillatorOptions { Frequency = double.NaN },
                new AudioOscillatorOptions { Frequency = double.PositiveInfinity },
            }
        )
        {
            AudioExceptionTests.Refused<AudioError.InvalidParameter>(() => Audio.Audio.PlayOscillator(options));
            AudioExceptionTests.Refused<AudioError.InvalidParameter>(() => voice.Oscillator = options);
        }
        var waveform = new AudioOscillatorOptions { Waveform = (AudioWaveform)5 };
        Assert.Throws<ArgumentOutOfRangeException>(() => Audio.Audio.PlayOscillator(waveform));
        Assert.Throws<ArgumentOutOfRangeException>(() => voice.Oscillator = waveform);
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            Audio.Audio.PlayOscillator(options: new AudioPlayOptions { Looping = true })
        );
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            Audio.Audio.PlayOscillator(options: new AudioPlayOptions { StartTime = 1 })
        );
        Assert.Throws<ArgumentException>(() =>
            Audio.Audio.PlayOscillator(options: new AudioPlayOptions { Placement = default(AudioPlacement) })
        );
        foreach (double phase in new[] { -0.1, 1, double.NaN, double.PositiveInfinity, double.NegativeInfinity })
            AudioExceptionTests.Refused<AudioError.InvalidParameter>(() => voice.ResetOscillatorPhase(phase));
    }

    [Fact]
    public void LiveOscillatorsRequireAnAudioWorld()
    {
        Assert.Throws<InvalidOperationException>(() => Audio.Audio.PlayOscillator());
        Assert.Throws<InvalidOperationException>(() =>
            Audio.Audio.PlayOscillator(new(), new AudioPlayOptions { Placement = AudioPlacement.At2D(Vector2.Zero) })
        );
        Assert.Throws<InvalidOperationException>(() =>
            Audio.Audio.PlayOscillator(new(), new AudioPlayOptions { Placement = AudioPlacement.At3D(Vector3.Zero) })
        );
        var voice = new AudioVoice(42);
        Assert.Throws<InvalidOperationException>(() => voice.Oscillator);
        Assert.Throws<InvalidOperationException>(() => voice.Oscillator = new AudioOscillatorOptions());
        Assert.Throws<InvalidOperationException>(() => default(AudioVoice).Oscillator);
        Assert.Throws<InvalidOperationException>(() => voice.ResetOscillatorPhase());
        Assert.Throws<InvalidOperationException>(() => voice.ResetOscillatorPhase(0.25));
        Assert.Throws<InvalidOperationException>(() => default(AudioVoice).ResetOscillatorPhase());
    }
}
