using System.Runtime.InteropServices;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class AudioPlayOptionsTests
{
    [Fact]
    public void PlaybackScopeOwnsTheMatrixDescriptorAndGainsUntilDisposal()
    {
        var matrix = new AudioChannelMixMatrix(1, 2, [0.5f, -0.25f]);
        using var scope = new AudioPlayScope(new AudioPlayOptions { MixMatrix = matrix });
        matrix[0, 0] = 7;
        GC.Collect();
        var descriptor = Marshal.PtrToStructure<FfiAudioMixMatrix>(scope.MixMatrix);
        Assert.Equal((ushort)1, descriptor.InputChannels);
        Assert.Equal((ushort)2, descriptor.OutputChannels);
        Assert.Equal(2u, descriptor.GainCount);
        float[] gains = new float[2];
        Marshal.Copy(descriptor.Gains, gains, 0, 2);
        Assert.Equal(new[] { 0.5f, -0.25f }, gains);
        scope.Dispose();
        Assert.Equal(IntPtr.Zero, scope.MixMatrix);
        using var defaults = new AudioPlayScope(default);
        Assert.Equal(IntPtr.Zero, defaults.MixMatrix);
    }

    [Fact]
    public void PlaybackScopeOwnsMarkersAndPresetsThroughTheNativeCall()
    {
        float[] markers = [0.5f, 0.25f];
        using var scope = new AudioPlayScope(new AudioPlayOptions {
            MarkerPositions = markers, UseClipMarkers = false,
            LoopRegion = new AudioLoopRegion(0x100000001, 0x100000009),
            Preset = new AudioVoicePreset { Effects = [new AudioEffectPreset(AudioEffectType.Gain)] },
        });
        markers[0] = 9;
        GC.Collect();
        FfiAudioPlayOptions value = scope.Value;
        Assert.Equal(2u, scope.MarkerCount);
        float[] copied = new float[2];
        Marshal.Copy(scope.MarkerPositions, copied, 0, 2);
        Assert.Equal(new[] { 0.5f, 0.25f }, copied);
        Assert.Equal(0x100000001ul, value.LoopStart);
        Assert.Equal(0x100000009ul, value.LoopEnd);
        Assert.Equal((uint)(FfiAudioPlayOptionFlags.IgnoreClipMarkers | FfiAudioPlayOptionFlags.LoopRegion), value.Flags);
        var preset = Marshal.PtrToStructure<FfiAudioVoicePreset>(scope.Preset);
        Assert.Equal(1u, preset.EffectCount);
        scope.Dispose();
        Assert.Equal(IntPtr.Zero, scope.MarkerPositions);
        Assert.Equal(IntPtr.Zero, scope.Preset);
    }

    [Fact]
    public void ClipCuesAreEnabledByDefaultAndInvalidMarkersAndLoopsFailBeforeNativeCalls()
    {
        using var scope = new AudioPlayScope(default);
        Assert.Equal(0u, scope.Value.Flags);
        Assert.Equal(0u, scope.MarkerCount);
        Assert.Equal(IntPtr.Zero, scope.MarkerPositions);
        foreach (float invalid in new[] { float.NaN, float.PositiveInfinity, -1f })
            Assert.Throws<ArgumentOutOfRangeException>(() => new AudioPlayScope(new AudioPlayOptions { MarkerPositions = [invalid] }));
        Assert.Throws<ArgumentException>(() => new AudioPlayScope(new AudioPlayOptions { MarkerPositions = new float[4097] }));
        Assert.Throws<ArgumentOutOfRangeException>(() => new AudioPlayScope(new AudioPlayOptions { LoopRegion = new(4, 4) }));
        Assert.Throws<ArgumentOutOfRangeException>(() => new AudioPlayScope(new AudioPlayOptions { LoopRegion = new(4, 3) }));
        Assert.Throws<ArgumentException>(() => Audio.PlayOscillator(options: new AudioPlayOptions { LoopRegion = new(4, 8) }));
        Assert.Throws<ArgumentOutOfRangeException>(() => new AudioPlayScope(new AudioPlayOptions {
            MarkerPositions = [0.25f], Preset = new AudioVoicePreset { Effects = [new AudioEffectPreset(AudioEffectType.Custom)] },
        }));
    }
}
