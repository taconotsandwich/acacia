using System.Runtime.InteropServices;
using Acacia.Engine.Audio;
using Xunit;

namespace Acacia.Engine.Tests;

public class AudioDevicesTests
{
    [Fact]
    public void FfiAudioDeviceInfo_MatchesNativeLayout()
    {
        Assert.Equal(12, Marshal.SizeOf<FfiAudioDeviceInfo>());
        Assert.Equal(8, Marshal.OffsetOf<FfiAudioDeviceInfo>(nameof(FfiAudioDeviceInfo.Backend)).ToInt32());
        Assert.Equal(0, Marshal.OffsetOf<FfiAudioDeviceInfo>(nameof(FfiAudioDeviceInfo.Kind)).ToInt32());
        Assert.Equal(1, Marshal.OffsetOf<FfiAudioDeviceInfo>(nameof(FfiAudioDeviceInfo.IsDefault)).ToInt32());
        Assert.Equal(2, Marshal.OffsetOf<FfiAudioDeviceInfo>(nameof(FfiAudioDeviceInfo.Channels)).ToInt32());
        Assert.Equal(4, Marshal.OffsetOf<FfiAudioDeviceInfo>(nameof(FfiAudioDeviceInfo.SampleRate)).ToInt32());
    }

    [Fact]
    public void AudioDeviceKind_ValuesMatchNativeEncoding()
    {
        Assert.Equal(0, (byte)AudioDeviceKind.Input);
        Assert.Equal(1, (byte)AudioDeviceKind.Output);
    }

    [Fact]
    public void InvalidArguments_ThrowBeforeNativeCall()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioDevices.Watch(TimeSpan.Zero));
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioDevices.Watch(TimeSpan.FromMilliseconds(0.25)));
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioDevices.Watch(TimeSpan.FromSeconds(-1)));
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioDevices.Watch(TimeSpan.FromDays(60)));
        Assert.Throws<ArgumentException>(() => AudioDevices.Find(AudioDeviceKind.Input, ""));
        Assert.Throws<ArgumentException>(() => AudioDevices.Find(AudioDeviceKind.Input, "   "));
        Assert.Throws<ArgumentNullException>(() => AudioDevices.Find(AudioDeviceKind.Input, null!));
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioDevices.Find((AudioDeviceKind)7, "core:mic"));
        Assert.Throws<ArgumentNullException>(() => AudioDevices.OnListChanged(null!));
    }

    [Fact]
    public void WithoutAWorld_EveryCallThrows()
    {
        Assert.Throws<InvalidOperationException>(() => AudioDevices.List());
        Assert.Throws<InvalidOperationException>(() => AudioDevices.Inputs());
        Assert.Throws<InvalidOperationException>(() => AudioDevices.Outputs());
        Assert.Throws<InvalidOperationException>(() => AudioDevices.DefaultInput);
        Assert.Throws<InvalidOperationException>(() => AudioDevices.DefaultOutput);
        Assert.Throws<InvalidOperationException>(() => AudioDevices.Find(AudioDeviceKind.Output, "core:speakers"));
        Assert.Throws<InvalidOperationException>(() => AudioDevices.Generation);
        Assert.Throws<InvalidOperationException>(() => AudioDevices.Refresh());
        Assert.Throws<InvalidOperationException>(() => AudioDevices.Watch(TimeSpan.FromSeconds(1)));
        Assert.Throws<InvalidOperationException>(() => AudioDevices.Unwatch());
        Assert.Throws<InvalidOperationException>(() => AudioDevices.IsWatching);
    }
}
