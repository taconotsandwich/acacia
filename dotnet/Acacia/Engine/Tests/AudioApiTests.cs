using System.Runtime.InteropServices;

using Xunit;

namespace Acacia.Engine.Tests;

public class AudioApiTests
{
    [Fact]
    public void AudioBusIds_MatchDefaultMixerLayout()
    {
        Assert.Equal(0u, AudioBusId.Master.Value);
        Assert.Equal(1u, AudioBusId.Music.Value);
        Assert.Equal(2u, AudioBusId.Sfx.Value);
        Assert.Equal(3u, AudioBusId.Voice.Value);
        Assert.Equal(4u, AudioBusId.Ui.Value);
    }

    [Fact]
    public void AudioMixer_DefaultBusHandlesUseTypedIds()
    {
        Assert.Equal(AudioBusId.Master, AudioMixer.MasterBus.Id);
        Assert.Equal(AudioBusId.Music, AudioMixer.MusicBus.Id);
        Assert.Equal(AudioBusId.Sfx, AudioMixer.SfxBus.Id);
        Assert.Equal(AudioBusId.Voice, AudioMixer.VoiceBus.Id);
        Assert.Equal(AudioBusId.Ui, AudioMixer.UiBus.Id);
        Assert.Equal(AudioMixer.SfxBus, AudioMixer.GetBus(AudioBusId.Sfx));
    }

    [Fact]
    public void AudioClipLoadType_ValuesMatchNativeEncoding()
    {
        Assert.Equal(0, (byte)AudioClipLoadType.Buffer);
        Assert.Equal(1, (byte)AudioClipLoadType.Streaming);
    }

    [Fact]
    public void FfiAudioPlayOptions_UsesExplicitFlagsOnly()
    {
        FfiAudioPlayOptions ffi = FfiAudioPlayOptions.From(new AudioPlayOptions
        {
            Bus = AudioBusId.Sfx,
            Volume = 0.5f,
            Loop = false,
        });

        Assert.True(((FfiAudioPlayOptionFlags)ffi.Flags).HasFlag(FfiAudioPlayOptionFlags.Bus));
        Assert.True(((FfiAudioPlayOptionFlags)ffi.Flags).HasFlag(FfiAudioPlayOptionFlags.Volume));
        Assert.True(((FfiAudioPlayOptionFlags)ffi.Flags).HasFlag(FfiAudioPlayOptionFlags.Loop));
        Assert.False(((FfiAudioPlayOptionFlags)ffi.Flags).HasFlag(FfiAudioPlayOptionFlags.Pitch));
        Assert.Equal(AudioBusId.Sfx.Value, ffi.BusId);
        Assert.Equal(0.5f, ffi.Volume);
        Assert.Equal(0, ffi.LoopEnabled);
    }

    [Fact]
    public void FfiAudioPlayOptions_LayoutIsStable()
    {
        Assert.Equal(40, Marshal.SizeOf<FfiAudioPlayOptions>());
        Assert.Equal(0, Marshal.OffsetOf<FfiAudioPlayOptions>(nameof(FfiAudioPlayOptions.Flags)).ToInt32());
        Assert.Equal(4, Marshal.OffsetOf<FfiAudioPlayOptions>(nameof(FfiAudioPlayOptions.BusId)).ToInt32());
        Assert.Equal(8, Marshal.OffsetOf<FfiAudioPlayOptions>(nameof(FfiAudioPlayOptions.Volume)).ToInt32());
        Assert.Equal(12, Marshal.OffsetOf<FfiAudioPlayOptions>(nameof(FfiAudioPlayOptions.Pitch)).ToInt32());
        Assert.Equal(16, Marshal.OffsetOf<FfiAudioPlayOptions>(nameof(FfiAudioPlayOptions.Pan)).ToInt32());
        Assert.Equal(20, Marshal.OffsetOf<FfiAudioPlayOptions>(nameof(FfiAudioPlayOptions.StartTime)).ToInt32());
        Assert.Equal(24, Marshal.OffsetOf<FfiAudioPlayOptions>(nameof(FfiAudioPlayOptions.LoopEnabled)).ToInt32());
        Assert.Equal(25, Marshal.OffsetOf<FfiAudioPlayOptions>(nameof(FfiAudioPlayOptions.Priority)).ToInt32());
        Assert.Equal(26, Marshal.OffsetOf<FfiAudioPlayOptions>(nameof(FfiAudioPlayOptions.AttenuationMode)).ToInt32());
        Assert.Equal(28, Marshal.OffsetOf<FfiAudioPlayOptions>(nameof(FfiAudioPlayOptions.FadeInSeconds)).ToInt32());
        Assert.Equal(32, Marshal.OffsetOf<FfiAudioPlayOptions>(nameof(FfiAudioPlayOptions.AttenuationMinDistance)).ToInt32());
        Assert.Equal(36, Marshal.OffsetOf<FfiAudioPlayOptions>(nameof(FfiAudioPlayOptions.AttenuationMaxDistance)).ToInt32());
    }
}
