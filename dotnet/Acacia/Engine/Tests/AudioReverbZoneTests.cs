using System.Numerics;
using System.Runtime.InteropServices;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class AudioReverbZoneTests
{
    [Fact]
    public void ZoneBoundsAndMixSettingsRoundTripThroughTheNativeLayout()
    {
        Assert.Equal(64, Marshal.SizeOf<FfiAudioReverbZone>());
        Assert.Equal(52, Marshal.OffsetOf<FfiAudioReverbZone>(nameof(FfiAudioReverbZone.Bus)).ToInt32());
        Assert.Equal(56, Marshal.OffsetOf<FfiAudioReverbZone>(nameof(FfiAudioReverbZone.Priority)).ToInt32());
        foreach (var bounds in new[] {
            new AudioReverbZoneBounds(),
            AudioReverbZoneBounds.Sphere(new(1, 2, 3), 0.5f),
            AudioReverbZoneBounds.Box(new(-1, 2, 3), new(2, 3, 4), Quaternion.CreateFromAxisAngle(Vector3.UnitY, 0.5f)),
        })
        {
            var value = new AudioReverbZoneOptions {
                Bus = new(42), Bounds = bounds, Level = 0.5f, BlendDistance = 2, FadeSeconds = 0.25f,
                Priority = -300, ListenerMask = 0x80, Enabled = false,
            };
            Assert.Equal(value, AudioReverbZoneOptions.FromNative(value.ToNative()));
        }
    }

    [Fact]
    public void InvalidZoneSettingsFailBeforeNativeAccess()
    {
        foreach (var value in new[] {
            default(AudioReverbZoneOptions),
            new AudioReverbZoneOptions { Bounds = new() { Shape = (AudioReverbZoneShape)2 } },
            new AudioReverbZoneOptions { Bounds = AudioReverbZoneBounds.Sphere(new(float.NaN, 0, 0), 1) },
            new AudioReverbZoneOptions { Bounds = AudioReverbZoneBounds.Sphere(Vector3.Zero, 0) },
            new AudioReverbZoneOptions { Bounds = AudioReverbZoneBounds.Box(Vector3.Zero, Vector3.One, default) },
            new AudioReverbZoneOptions { Bounds = AudioReverbZoneBounds.Box(Vector3.Zero, Vector3.Zero, Quaternion.Identity) },
            new AudioReverbZoneOptions { Level = -1 },
            new AudioReverbZoneOptions { BlendDistance = float.PositiveInfinity },
            new AudioReverbZoneOptions { FadeSeconds = 61 },
        }) Assert.Throws<ArgumentOutOfRangeException>(() => Audio.AddReverbZone(value));
        Assert.Throws<InvalidOperationException>(() => Audio.AddReverbZone(new()));
        Assert.Throws<InvalidOperationException>(() => Audio.ReverbZones);
        Assert.Throws<InvalidOperationException>(() => default(AudioReverbZone).Settings);
        Assert.Throws<InvalidOperationException>(() => default(AudioReverbZone).Remove());
        Assert.Throws<InvalidOperationException>(() => new AudioReverbZone(42).Settings);
        Assert.Throws<InvalidOperationException>(() => { var zone = new AudioReverbZone(42); zone.Settings = new(); });
        Assert.Throws<InvalidOperationException>(() => new AudioReverbZone(42).Remove());
    }

    [Fact]
    public void VoiceReverbLevelRejectsInvalidValuesAndUnavailableVoices()
    {
        var voice = default(AudioVoice);
        foreach (float value in new[] { -1, float.NaN, float.PositiveInfinity })
            Assert.Throws<ArgumentOutOfRangeException>(() => voice.ReverbLevel = value);
        Assert.Throws<InvalidOperationException>(() => voice.ReverbLevel = 0);
        Assert.Throws<InvalidOperationException>(() => voice.ReverbLevel);
        Assert.Throws<InvalidOperationException>(() => new AudioVoice(12).ReverbLevel);
    }
}
