using Acacia.Engine.Audio;
using Xunit;

namespace Acacia.Engine.Tests;

public class AudioPcmStreamTests
{
    [Fact]
    public void InvalidStreamConfigurationIsRejectedBeforeNativeCreation()
    {
        foreach (
            AudioPcmStreamOptions options in new[]
            {
                new AudioPcmStreamOptions { Channels = 0 },
                new AudioPcmStreamOptions { Channels = 65 },
                new AudioPcmStreamOptions { SampleRate = 0 },
                new AudioPcmStreamOptions { LatencyMs = 0 },
                new AudioPcmStreamOptions { LatencyMs = uint.MaxValue, SampleRate = uint.MaxValue },
                new AudioPcmStreamOptions { Volume = float.NaN },
                new AudioPcmStreamOptions { FadeIn = new AudioFade { Seconds = -1 } },
            }
        )
            AudioExceptionTests.Refused<AudioError.InvalidParameter>(() => Audio.Audio.PlayPcmStream(options));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            Audio.Audio.PlayPcmStream(new AudioPcmStreamOptions { FadeIn = new AudioFade { Shape = (CurveShape)9 } })
        );
    }

    [Fact]
    public void PcmWriterNeedsAWorldAndReleasedHandlesRejectCalls()
    {
        Assert.Throws<InvalidOperationException>(() => Audio.Audio.PlayPcmStream());
        var stream = new AudioPcmStream(999, 42, new AudioPcmStreamOptions());
        Assert.Equal(new AudioVoice(42), stream.Voice);
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() => stream.TryResizeBuffer(0));
        Assert.Throws<InvalidOperationException>(() => stream.Status);
        Assert.Throws<InvalidOperationException>(() => stream.WriteInterleaved(new[] { 0.5f, -0.5f }));
        Assert.Throws<InvalidOperationException>(() => stream.Flush());
        Assert.Throws<InvalidOperationException>(() => stream.Finish());
        Assert.Throws<InvalidOperationException>(() => stream.Dispose());
        Assert.Throws<ObjectDisposedException>(() => stream.Status);
        Assert.Throws<ObjectDisposedException>(() => stream.WriteInterleaved(Array.Empty<float>()));
        Assert.Throws<ObjectDisposedException>(() => stream.Flush());
        Assert.Throws<ObjectDisposedException>(() => stream.Finish());
        stream.Dispose();
    }
}
