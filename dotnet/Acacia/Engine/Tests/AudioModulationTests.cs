using System.Runtime.InteropServices;
using Xunit;

namespace Acacia.Engine.Tests;

public class AudioModulationTests
{
    [Fact]
    public void EventModulationValidatesSlotsValuesAndOwnershipBeforeNativeCalls()
    {
        var instance = new AudioEventInstance(42);
        foreach (int slot in new[] { -1, 8, int.MaxValue })
        {
            Assert.Throws<ArgumentOutOfRangeException>(() => instance.SetVolumeModulator(slot, null));
            Assert.Throws<ArgumentOutOfRangeException>(() => instance.GetVolumeModulator(slot));
        }
        Assert.Throws<ArgumentOutOfRangeException>(() => instance.SetVolumeModulator(0, new AudioRandomModulator(1, 0)));
        Assert.Throws<InvalidOperationException>(() => instance.SetVolumeModulator(0, null));
        Assert.Throws<InvalidOperationException>(() => instance.GetVolumeModulator(0));
        instance.Invalidate();
        Assert.Throws<ObjectDisposedException>(() => instance.SetVolumeModulator(0, null));
        Assert.Throws<ObjectDisposedException>(() => instance.GetVolumeModulator(0));
    }

    [Fact]
    public void ModulatorKindsRoundtripWithoutLosingSeedsOrEnvelopeTimes()
    {
        AudioVolumeModulator[] values = [
            new AudioLfoModulator(AudioLfoWaveform.Triangle, 2, 0.25f, 0.75f, 0.5f),
            new AudioAhdsrModulator(0.01f, 0.02f, 0.03f, 0.5f, 0.04f),
            new AudioRandomModulator(0.5f, 2f, 3, 0x123456789abcdef0),
        ];
        foreach (AudioVolumeModulator value in values)
            Assert.Equal(value, AudioVolumeModulator.FromNative(value.ToNative()));
        Assert.Null(AudioVolumeModulator.FromNative(default));
        Assert.Equal(48, Marshal.SizeOf<FfiAudioVolumeModulator>());
        Assert.Equal(12, Marshal.OffsetOf<FfiAudioVolumeModulator>(nameof(FfiAudioVolumeModulator.Min)).ToInt32());
        Assert.Equal(44, Marshal.OffsetOf<FfiAudioVolumeModulator>(nameof(FfiAudioVolumeModulator.Release)).ToInt32());
    }

    [Fact]
    public void InvalidModulatorsAndSlotsFailBeforeCallingNativeCode()
    {
        AudioVolumeModulator[] invalid = [
            new AudioLfoModulator((AudioLfoWaveform)4, 1),
            new AudioLfoModulator(AudioLfoWaveform.Sine, 0),
            new AudioLfoModulator(AudioLfoWaveform.Sine, 1001),
            new AudioLfoModulator(AudioLfoWaveform.Sine, 1, Phase: 1),
            new AudioLfoModulator(AudioLfoWaveform.Sine, 1, Phase: float.NaN),
            new AudioAhdsrModulator(-1, 0, 0, 1, 0),
            new AudioAhdsrModulator(0, 0, 0, 2, 0),
            new AudioAhdsrModulator(0, 0, 0, 1, float.PositiveInfinity),
            new AudioRandomModulator(2, 1),
            new AudioRandomModulator(0, 17),
            new AudioRandomModulator(0, 1, float.NaN),
        ];
        foreach (AudioVolumeModulator value in invalid)
            Assert.Throws<ArgumentOutOfRangeException>(() => default(AudioVoice).SetVolumeModulator(0, value));
        foreach (int slot in new[] { -1, 8, int.MaxValue })
        {
            Assert.Throws<ArgumentOutOfRangeException>(() => default(AudioVoice).SetVolumeModulator(slot, null));
            Assert.Throws<ArgumentOutOfRangeException>(() => default(AudioVoice).GetVolumeModulator(slot));
        }
        Assert.Throws<InvalidOperationException>(() => new AudioVoice(42).SetVolumeModulator(0, null));
        Assert.Throws<InvalidOperationException>(() => new AudioVoice(42).GetVolumeModulator(0));
    }
}
