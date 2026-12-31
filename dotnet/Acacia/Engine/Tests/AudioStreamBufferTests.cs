using Acacia.Engine.Audio;
using Xunit;

namespace Acacia.Engine.Tests;

public class AudioStreamBufferTests
{
    [Fact]
    public void BufferLimitsAreValidatedBeforeCallingNative()
    {
        foreach (
            AudioStreamBufferOptions options in new[]
            {
                new AudioStreamBufferOptions { RingMs = 0 },
                new AudioStreamBufferOptions { RingMs = 10001 },
                new AudioStreamBufferOptions { DecodeFrames = 127 },
                new AudioStreamBufferOptions { DecodeFrames = 16385 },
                new AudioStreamBufferOptions { ReadChunkBytes = 255 },
                new AudioStreamBufferOptions { ReadChunkBytes = 1048577 },
                new AudioStreamBufferOptions { RefillPercent = 0 },
                new AudioStreamBufferOptions { RefillPercent = 101 },
                new AudioStreamBufferOptions { PrebufferPercent = 51 },
                new AudioStreamBufferOptions { PrebufferPercent = uint.MaxValue },
            }
        )
            AudioExceptionTests.Refused(AudioError.InvalidParameter, () => Audio.Audio.StreamBuffers = options);
    }

    [Fact]
    public void BufferControlsRequireAnAudioWorld()
    {
        Assert.Throws<InvalidOperationException>(() => Audio.Audio.StreamBuffers);
        Assert.Throws<InvalidOperationException>(() => Audio.Audio.StreamBuffers = new AudioStreamBufferOptions());
    }
}
