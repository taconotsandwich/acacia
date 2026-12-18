using System.Runtime.InteropServices;
using Acacia.Engine.Audio;
using Xunit;

namespace Acacia.Engine.Tests;

public class AudioStreamBufferingTests
{
    [Fact]
    public void BufferingPreservesNanosecondsAndDistinguishesUnknownFromZero()
    {
        Assert.Equal(48, Marshal.SizeOf<FfiAudioStreamBuffering>());
        Assert.Equal(
            8,
            Marshal.OffsetOf<FfiAudioStreamBuffering>(nameof(FfiAudioStreamBuffering.RequestedLatencyNanos)).ToInt32()
        );
        Assert.Equal(
            40,
            Marshal.OffsetOf<FfiAudioStreamBuffering>(nameof(FfiAudioStreamBuffering.DeviceLatencyNanos)).ToInt32()
        );
        FfiAudioStreamBuffering native = new()
        {
            Present = 379,
            RequestedFrames = 256,
            RequestedLatencyNanos = 10_666_666,
            CallbackFrames = 999,
            MaximumFrames = 512,
            TargetFrames = 480,
            PrebufferFrames = 0,
            MinimumRequestFrames = 256,
            FragmentFrames = 999,
            DeviceLatencyNanos = 5_000_000_123,
        };
        Assert.Equal(
            new AudioStreamBuffering(256, 10_666_666, null, 512, 480, 0, 256, null, 5_000_000_123),
            AudioStreamBuffering.FromNative(native)
        );
        native.Present = 396;
        native.CallbackFrames = 120;
        native.MaximumFrames = 960;
        native.FragmentFrames = 120;
        native.DeviceLatencyNanos = 0;
        Assert.Equal(
            new AudioStreamBuffering(null, null, 120, 960, null, null, null, 120, 0),
            AudioStreamBuffering.FromNative(native)
        );
        native.Present = 0;
        Assert.Equal(default, AudioStreamBuffering.FromNative(native));
    }
}
