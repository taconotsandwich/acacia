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
    public void PrefetchesRequireALoadedClipAndRefuseUseAfterDisposal()
    {
        Assert.Throws<ArgumentNullException>(() => Audio.Audio.PrefetchStream(null!));
        Assert.Throws<InvalidOperationException>(() =>
            Audio.Audio.PrefetchStream(new AudioClipAsset(AssetId.FromStableName("audio:prefetch"), 1))
        );
        var prefetch = new AudioStreamPrefetch(12);
        Assert.Throws<InvalidOperationException>(() => _ = prefetch.Frames);
        Assert.Throws<InvalidOperationException>(() => prefetch.Dispose());
        prefetch.Dispose();
        Assert.Throws<ObjectDisposedException>(() => _ = prefetch.Frames);
    }

    [Fact]
    public void BufferControlsRequireAnAudioWorld()
    {
        Assert.Throws<InvalidOperationException>(() => Audio.Audio.StreamBuffers);
        Assert.Throws<InvalidOperationException>(() => Audio.Audio.StreamBuffers = new AudioStreamBufferOptions());
    }
}
