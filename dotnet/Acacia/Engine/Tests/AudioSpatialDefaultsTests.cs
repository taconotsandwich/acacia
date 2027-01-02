using System.Numerics;
using Acacia.Engine.Audio;
using Acacia.Engine.Physics;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class AudioSpatialDefaultsTests
{
    [Fact]
    public void AnUnsetAttenuationFallsByTheInverseSquareFromOneToAHundredMeters()
    {
        AudioAttenuation unset = default;
        Assert.Equal(1f, unset.MinDistance);
        Assert.Equal(100f, unset.MaxDistance);
        Assert.Equal(new AudioAttenuationMode.InverseSquared(), unset.Model);
        Assert.Equal(new AudioAttenuation(), unset);
        Assert.Equal(
            unset,
            new AudioAttenuation
            {
                MinDistance = 1f,
                MaxDistance = 100f,
                Model = new AudioAttenuationMode.InverseSquared(),
            }
        );
        Assert.Throws<ArgumentNullException>(() => new AudioAttenuation { Model = null! });
    }

    [Fact]
    public void CustomModelsAreEqualByTheirPoints()
    {
        var first = new AudioAttenuationMode.Custom([new(1f, 1f), new(4f, 0f)]);
        var same = new AudioAttenuationMode.Custom([new(1f, 1f), new(4f, 0f)]);
        Assert.Equal(first, same);
        Assert.Equal(first.GetHashCode(), same.GetHashCode());
        Assert.NotEqual(first, new AudioAttenuationMode.Custom([new(1f, 1f)]));
        Assert.NotEqual<AudioAttenuationMode>(new AudioAttenuationMode.Linear(), new AudioAttenuationMode.Inverse());
    }

    [Fact]
    public void EveryModelKeepsItsNativeCode()
    {
        AudioAttenuationMode[] models =
        [
            new AudioAttenuationMode.Linear(),
            new AudioAttenuationMode.Inverse(),
            new AudioAttenuationMode.InverseSquared(),
            new AudioAttenuationMode.Logarithmic(),
            new AudioAttenuationMode.Custom([new(2f, 0.5f)]),
        ];
        for (byte code = 0; code < models.Length; code++)
        {
            Assert.Equal(code, models[code].Code);
            Assert.Equal(models[code], AudioAttenuationMode.FromNative(code, [new(2f, 0.5f)]));
        }
        Assert.Throws<InvalidOperationException>(() => AudioAttenuationMode.FromNative(5, []));
    }

    [Fact]
    public void UnsetSpatialSettingsReadAsTheirDefaults()
    {
        Assert.Equal(new AudioCone(), default);
        Assert.Equal(MathF.Tau, default(AudioCone).InnerAngle);
        Assert.Equal(MathF.Tau, default(AudioCone).OuterAngle);
        Assert.Equal(1f, default(AudioCone).OuterGain);
        Assert.Equal(Vector3.UnitZ, default(AudioCone).Forward);
        default(AudioCone).Validate();

        AudioListener listener = default;
        Assert.Equal(Vector3.UnitZ, listener.Forward);
        Assert.Equal(Vector3.UnitY, listener.Up);
        Assert.Equal((1f, 1f, true), (listener.Volume, listener.Weight, listener.Enabled));
        Assert.Equal(new AudioListener(), AudioListener.FromNative(listener.ToNative()));

        Assert.Equal((byte)255, default(AudioListenerSelection).Mask);
        Assert.Equal(new AudioListenerSelection(), default);

        AudioGeometryOcclusion geometry = default;
        Assert.Equal(AudioGeometryDimension.ThreeD, geometry.Dimension);
        Assert.Equal(PhysicsLayerMask.All, geometry.LayerMask);
        Assert.Equal(new AudioOcclusion { Occlusion = 1f }, geometry.Blocked);
        Assert.Equal(0.1f, geometry.QueryIntervalSeconds);

        AudioTimeStretchOptions stretch = default;
        Assert.Equal(
            (1f, 0f, AudioTimeStretchQuality.Balanced),
            (stretch.Tempo, stretch.TransposeSemitones, stretch.Quality)
        );
        Assert.Equal(new AudioTimeStretchOptions(), stretch);
        stretch.Validate();

        Assert.Equal(new AudioAmbisonicOptions(), default);
        Assert.Equal(Quaternion.Identity, default(AudioAmbisonicOptions).Rotation);
    }

    [Fact]
    public void UnsetSettingsReadAsTheDefaults()
    {
        Assert.Equal(1f, default(AudioPlayOptions).Volume);
        Assert.Equal(1f, default(AudioPlayOptions).PlaybackRate);
        Assert.True(default(AudioPlayOptions).UseClipMarkers);
        Assert.Equal(new AudioPlayOptions(), new AudioPlayOptions { Volume = 1f, UseClipMarkers = true });
        Assert.Equal(1024, default(AudioOnsetOptions).WindowSize);
        Assert.Equal(new AudioOnsetOptions(), new AudioOnsetOptions { WindowSize = 1024 });
        Assert.Equal(128u, default(MidiSamplerOptions).Queue.Capacity);
        Assert.Equal(1024u, default(MidiQueueOptions).Capacity);
    }

    [Fact]
    public void AnUnsetKeyRangeHoldsEveryKeyAndOneOfKeyZeroHoldsOnlyIt()
    {
        Assert.True(default(MidiKeyRange).Contains(127));
        Assert.Equal(new MidiKeyRange(0, 127), default);
        Assert.False(new MidiKeyRange(0, 0).Contains(1));
    }

    [Fact]
    public void MonitoringCorrectsDriftUnlessItIsTurnedOff()
    {
        Assert.Equal(new AudioInputDriftOptions(), default(AudioInputMonitorOptions).Drift);
        Assert.Null(new AudioInputMonitorOptions { Drift = null }.Drift);
    }
}
