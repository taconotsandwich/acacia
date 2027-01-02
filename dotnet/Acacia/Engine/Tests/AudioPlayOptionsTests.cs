using System.Runtime.InteropServices;
using Acacia.Engine.Audio;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class AudioPlayOptionsTests
{
    [Fact]
    public void UnsetOptionsPlayTheWholeClipOnceAtFullVolume()
    {
        var unset = default(AudioPlayOptions);
        Assert.Equal(1f, unset.Volume);
        Assert.Equal(1f, unset.PlaybackRate);
        Assert.Equal(AudioBusId.Master, unset.Bus);
        Assert.Equal((byte)128, unset.Priority.Value);
        Assert.Equal(AudioFade.Immediate, unset.FadeIn);
        Assert.True(unset.UseClipMarkers);
        Assert.False(unset.Looping);
        Assert.Empty(unset.MarkerPositions);
        Assert.Equal(
            unset,
            new AudioPlayOptions
            {
                Volume = 1f,
                PlaybackRate = 1f,
                UseClipMarkers = true,
            }
        );
        Assert.True(default(AudioSpawnOptions).AutoPlay);
        Assert.False(default(AudioSpawnOptions).AutoDestroy);
        Assert.Equal(unset, default(AudioSpawnOptions).Playback);
    }

    [Fact]
    public void PlaybackScopeOwnsTheMatrixDescriptorAndGainsUntilDisposal()
    {
        var matrix = new AudioChannelMixMatrix(1, 2, [0.5f, -0.25f]);
        using var scope = new AudioPlayScope(new AudioPlayOptions { MixMatrix = matrix });
        matrix.SetGain(0, 0, 7);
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
    public void PlaybackScopeCommitsPendingTransformWrites() =>
        PendingTransformWrites.AssertCommittedBy(new Entity(1), () => new AudioPlayScope(default).Dispose());

    [Fact]
    public void PlaybackScopeOwnsMarkersAndPresetsThroughTheNativeCall()
    {
        float[] markers = [0.5f, 0.25f];
        using var scope = new AudioPlayScope(
            new AudioPlayOptions
            {
                MarkerPositions = markers,
                UseClipMarkers = false,
                LoopRegion = new AudioLoopRegion(0x100000001, 0x100000009),
                Preset = new AudioPreset { Effects = [new AudioEffectPreset(AudioEffectKind.Gain)] },
            }
        );
        markers[0] = 9;
        GC.Collect();
        FfiAudioPlayOptions value = scope.Value;
        Assert.Equal(2u, scope.MarkerCount);
        float[] copied = new float[2];
        Marshal.Copy(scope.MarkerPositions, copied, 0, 2);
        Assert.Equal(new[] { 0.5f, 0.25f }, copied);
        Assert.Equal(0x100000001ul, value.LoopStart);
        Assert.Equal(0x100000009ul, value.LoopEnd);
        Assert.Equal(
            (uint)(FfiAudioPlayOptionFlags.IgnoreClipMarkers | FfiAudioPlayOptionFlags.LoopRegion),
            value.Flags
        );
        var preset = Marshal.PtrToStructure<FfiAudioPreset>(scope.Preset);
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
            AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
                new AudioPlayScope(new AudioPlayOptions { MarkerPositions = [invalid] })
            );
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            new AudioPlayScope(new AudioPlayOptions { MarkerPositions = new float[4097] })
        );
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            new AudioPlayScope(new AudioPlayOptions { LoopRegion = new(4, 4) })
        );
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            new AudioPlayScope(new AudioPlayOptions { LoopRegion = new(4, 3) })
        );
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            Audio.Audio.PlayOscillator(options: new AudioPlayOptions { LoopRegion = new(4, 8) })
        );
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            new AudioPlayScope(
                new AudioPlayOptions
                {
                    MarkerPositions = [0.25f],
                    Preset = new AudioPreset { Effects = [new AudioEffectPreset(AudioEffectKind.Custom)] },
                }
            )
        );
    }

    [Fact]
    public void CustomAttenuationOwnsItsPointsAndRejectsInvalidCurvesBeforeNativeCalls()
    {
        AudioAttenuationPoint[] points = [new(1f, 1f), new(11f, 0.25f)];
        var attenuation = new AudioAttenuation { Model = new AudioAttenuationMode.Custom(points) };
        using var scope = new AudioPlayScope(new AudioPlayOptions { Attenuation = attenuation });
        points[0] = new(float.NaN, float.NaN);
        GC.Collect();
        Assert.Equal((byte)4, scope.Value.AttenuationMode);
        Assert.Equal(2u, scope.AttenuationCurveCount);
        Assert.Equal((uint)FfiAudioPlayOptionFlags.Attenuation, scope.Value.Flags);
        float[] copied = new float[4];
        Marshal.Copy(scope.AttenuationCurve, copied, 0, copied.Length);
        Assert.Equal(new[] { 1f, 1f, 11f, 0.25f }, copied);
        scope.Dispose();
        Assert.Equal(IntPtr.Zero, scope.AttenuationCurve);
        Assert.Equal(0u, scope.AttenuationCurveCount);
        AudioAttenuationPoint[][] invalid =
        [
            [new(1f, 1f), new(1f, 0f)],
            [new(2f, 1f), new(1f, 0f)],
            [new(-1f, 1f)],
            [new(float.NaN, 1f)],
            [new(float.PositiveInfinity, 1f)],
            [new(1f, float.NaN)],
            [new(1f, -0.1f)],
            [new(1f, 1.1f)],
            new AudioAttenuationPoint[4097],
        ];
        foreach (AudioAttenuationPoint[] curve in invalid)
            Assert.ThrowsAny<ArgumentException>(() =>
                new AudioPlayScope(
                    new AudioPlayOptions { Attenuation = new() { Model = new AudioAttenuationMode.Custom(curve) } }
                )
            );
        using var empty = new AudioPlayScope(
            new AudioPlayOptions { Attenuation = new() { Model = new AudioAttenuationMode.Custom([]) } }
        );
        Assert.Equal((byte)4, empty.Value.AttenuationMode);
        Assert.Equal(IntPtr.Zero, empty.AttenuationCurve);
    }
}
