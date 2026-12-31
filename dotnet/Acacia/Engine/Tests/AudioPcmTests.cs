using System.Runtime.InteropServices;
using Acacia.Engine.Audio;
using Xunit;

namespace Acacia.Engine.Tests;

public class AudioPcmTests
{
    [Fact]
    public void MetadataPreservesNativeWidthsAndValues()
    {
        Assert.Equal(8, Marshal.SizeOf<FfiAudioPcmFormat>());
        Assert.Equal(4, Marshal.OffsetOf<FfiAudioPcmFormat>(nameof(FfiAudioPcmFormat.Channels)).ToInt32());
        Assert.Equal(24, Marshal.SizeOf<FfiAudioPcmStatus>());
        Assert.Equal(8, Marshal.OffsetOf<FfiAudioPcmStatus>(nameof(FfiAudioPcmStatus.DroppedFrames)).ToInt32());
        Assert.Equal(16, Marshal.OffsetOf<FfiAudioPcmStatus>(nameof(FfiAudioPcmStatus.Finished)).ToInt32());
        var native = new FfiAudioPcmRead
        {
            Frames = 4,
            SourceFrame = 1ul << 40,
            DspSample = 1ul << 41,
            HostTimeNanos = 1ul << 60,
            DspSampleRate = 96_000,
            DroppedFrames = 13,
            Discontinuous = 1,
            TimestampSource = 3,
        };
        Assert.Equal(
            new AudioPcmRead(4, 1ul << 40, 1ul << 60, 1ul << 41, 96_000, 13, true, AudioTimestampSource.Dsp),
            AudioPcmRead.FromNative(native)
        );
    }

    [Fact]
    public void InvalidCapacityFailsBeforeTheNativeCall()
    {
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            AudioMixer.SubscribePcm(AudioBusId.Master, new AudioPcmOptions { CapacityFrames = 0 })
        );
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            AudioMixer.SubscribePcm(AudioBusId.Master, new AudioPcmOptions { CapacityFrames = 1_048_577 })
        );
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            new AudioInputSession(1).SubscribePcm(new AudioPcmOptions { CapacityFrames = 0 })
        );
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            default(AudioVoice).SubscribePcm(new AudioPcmOptions { CapacityFrames = 0 })
        );
    }

    [Fact]
    public void MissingWorldThrowsAndDisposalPreventsFurtherNativeCalls()
    {
        Assert.Throws<InvalidOperationException>(() => AudioMixer.SubscribePcm(AudioBusId.Master));
        Assert.Throws<InvalidOperationException>(() => new AudioInputSession(1).SubscribePcm());
        Assert.Throws<InvalidOperationException>(() => default(AudioVoice).SubscribePcm());
        var reader = new AudioPcmSubscription(1);
        Assert.Throws<InvalidOperationException>(() => reader.Format);
        Assert.Throws<InvalidOperationException>(() => reader.Status);
        Assert.Throws<InvalidOperationException>(() => reader.Read(Span<float>.Empty));
        Assert.Throws<InvalidOperationException>(reader.Stop);
        Assert.Throws<InvalidOperationException>(reader.Dispose);
        reader.Dispose();
        Assert.Throws<ObjectDisposedException>(() => reader.Format);
        Assert.Throws<ObjectDisposedException>(() => reader.Status);
        Assert.Throws<ObjectDisposedException>(() => reader.Read(new float[8]));
        Assert.Throws<ObjectDisposedException>(reader.Stop);
    }
}
