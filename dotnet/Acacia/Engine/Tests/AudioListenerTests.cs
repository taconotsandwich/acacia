using System.Numerics;
using System.Runtime.InteropServices;
using Acacia.Engine.Audio;
using Acacia.Engine.Zones;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class AudioListenerTests
{
    [Fact]
    public void GeometryOcclusionOptionsRoundTripAndValidateBeforeNativeAccess()
    {
        var value = new AudioGeometryOcclusion
        {
            Dimension = AudioGeometryDimension.TwoD,
            LayerMask = 0x80000000,
            IncludeTriggers = true,
            SurfaceMaterials = true,
            QueryIntervalSeconds = 0,
            Blocked = new AudioOcclusion { Occlusion = 0.8f, Obstruction = 0.4f },
        };
        Assert.Equal(value, AudioGeometryOcclusion.FromNative(value.ToNative()));
        Assert.Equal(20, Marshal.SizeOf<FfiAudioGeometryOcclusionOptions>());
        Assert.Equal(
            12,
            Marshal
                .OffsetOf<FfiAudioGeometryOcclusionOptions>(nameof(FfiAudioGeometryOcclusionOptions.LayerMask))
                .ToInt32()
        );
        Assert.Equal(
            16,
            Marshal
                .OffsetOf<FfiAudioGeometryOcclusionOptions>(nameof(FfiAudioGeometryOcclusionOptions.Dimension))
                .ToInt32()
        );
        Assert.Equal(
            18,
            Marshal
                .OffsetOf<FfiAudioGeometryOcclusionOptions>(nameof(FfiAudioGeometryOcclusionOptions.SurfaceMaterials))
                .ToInt32()
        );
        var plain = value with { SurfaceMaterials = false };
        Assert.Equal(plain, AudioGeometryOcclusion.FromNative(plain.ToNative()));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            default(AudioVoice).SetGeometryOcclusion(default(AudioGeometryOcclusion))
        );
        foreach (float interval in new[] { -1, 61, float.NaN, float.PositiveInfinity })
        {
            var options = value with { QueryIntervalSeconds = interval };
            AudioException refused = AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
                default(AudioVoice).SetGeometryOcclusion(options)
            );
            Assert.Equal(
                "invalid audio parameter geometry occlusion: query interval must be finite and in 0..=60 seconds",
                refused.Message
            );
        }
        var blocked = value with { Blocked = new AudioOcclusion { Obstruction = 2 } };
        AudioException occlusion = AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            default(AudioVoice).SetGeometryOcclusion(blocked)
        );
        Assert.Equal(
            "invalid audio parameter occlusion: occlusion and obstruction must be finite and in 0..=1",
            occlusion.Message
        );
        Assert.Throws<InvalidOperationException>(() => default(AudioVoice).SetGeometryOcclusion(value));
        Assert.Throws<InvalidOperationException>(() => default(AudioVoice).GeometryOcclusion);
        Assert.Throws<InvalidOperationException>(() => new AudioVoice(12).SetGeometryOcclusion(null));
    }

    [Fact]
    public void ListenerOcclusionValidatesBeforeNativeAccessAndRejectsEmptyVoices()
    {
        var voice = default(AudioVoice);
        foreach (int index in new[] { -1, 8, int.MaxValue })
        {
            AudioExceptionTests.Refused(AudioError.InvalidParameter, () => voice.GetListenerOcclusion(index));
            AudioExceptionTests.Refused(AudioError.InvalidParameter, () => voice.SetListenerOcclusion(index, null));
        }
        foreach (float value in new[] { -1, 2, float.NaN, float.PositiveInfinity })
        {
            AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
                voice.SetListenerOcclusion(0, new AudioOcclusion { Occlusion = value })
            );
            AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
                voice.SetListenerOcclusion(7, new AudioOcclusion { Obstruction = value })
            );
        }
        Assert.Throws<InvalidOperationException>(() => voice.GetListenerOcclusion(7));
        Assert.Throws<InvalidOperationException>(() => voice.SetListenerOcclusion(0, null));
        Assert.Throws<InvalidOperationException>(() =>
            voice.SetListenerOcclusion(7, new AudioOcclusion { Occlusion = 1 })
        );
        Assert.Throws<InvalidOperationException>(() => new AudioVoice(12).GetListenerOcclusion(0));
    }

    [Fact]
    public void SourceListenerAssignmentsValidateAndUseTheSharedSourceStruct()
    {
        Assert.Equal(60, Marshal.SizeOf<FfiAudioSource>());
        Assert.Equal(57, Marshal.OffsetOf<FfiAudioSource>(nameof(FfiAudioSource.ListenerMask)).ToInt32());
        Assert.Equal(58, Marshal.OffsetOf<FfiAudioSource>(nameof(FfiAudioSource.ListenerBlend)).ToInt32());
        var entity = new Entity(1);
        var a = new AudioSource3D(entity);
        var b = new AudioSource2D(entity);
        var invalid = new AudioListenerSelection(1, (AudioListenerBlend)255);
        Assert.Throws<ArgumentOutOfRangeException>(() => a.Listeners = invalid);
        Assert.Throws<ArgumentOutOfRangeException>(() => b.Listeners = invalid);
        Assert.Throws<InvalidOperationException>(() => a.Listeners);
        Assert.Throws<InvalidOperationException>(() => b.Listeners);
        Assert.Throws<InvalidOperationException>(() => a.Listeners = new(0, AudioListenerBlend.Nearest));
        Assert.Throws<InvalidOperationException>(() => b.Listeners = new(128, AudioListenerBlend.Weighted));
    }

    [Fact]
    public void SceneListenerIndicesAndWeightsValidateAndRequireNativeComponents()
    {
        var entity = new Entity(1);
        var a = new AudioListener3D(entity);
        var b = new AudioListener2D(entity);
        foreach (int index in new[] { -1, 8, 256 })
        {
            Assert.Throws<ArgumentOutOfRangeException>(() => a.Index = index);
            Assert.Throws<ArgumentOutOfRangeException>(() => b.Index = index);
        }
        foreach (float weight in new[] { -1, float.NaN, float.PositiveInfinity })
        {
            Assert.Throws<ArgumentOutOfRangeException>(() => a.Weight = weight);
            Assert.Throws<ArgumentOutOfRangeException>(() => b.Weight = weight);
        }
        Assert.Throws<InvalidOperationException>(() => a.Index);
        Assert.Throws<InvalidOperationException>(() => b.Index);
        Assert.Throws<InvalidOperationException>(() => a.Weight);
        Assert.Throws<InvalidOperationException>(() => b.Weight);
        Assert.Throws<InvalidOperationException>(() => a.Index = 7);
        Assert.Throws<InvalidOperationException>(() => b.Index = 0);
        Assert.Throws<InvalidOperationException>(() => a.Weight = 0);
        Assert.Throws<InvalidOperationException>(() => b.Weight = 2);
    }

    [Fact]
    public void ListenerPoseRoundTripsWithoutNarrowingItsRange()
    {
        var value = new AudioListener
        {
            Position = new(float.MaxValue, -3, 2),
            Velocity = new(5, 6, 7),
            Forward = Vector3.UnitZ * float.MaxValue,
            Up = Vector3.UnitY * float.Epsilon,
            Volume = 0.75f,
            Weight = 3,
            Enabled = false,
        };
        Assert.Equal(value, AudioListener.FromNative(value.ToNative()));
        Assert.Equal(60, Marshal.SizeOf<FfiAudioListener>());
        Assert.Equal(56, Marshal.OffsetOf<FfiAudioListener>(nameof(FfiAudioListener.Enabled)).ToInt32());
        Assert.Equal(new AudioListener(), AudioListener.FromNative(new AudioListener().ToNative()));
    }

    [Fact]
    public void InvalidListenerInputsFailBeforeNativeAccess()
    {
        foreach (
            var value in new[]
            {
                default(AudioListener),
                new AudioListener { Forward = Vector3.Zero },
                new AudioListener { Forward = Vector3.UnitY },
                new AudioListener { Position = new(float.NaN, 0, 0) },
                new AudioListener { Velocity = new(float.PositiveInfinity, 0, 0) },
                new AudioListener { Volume = -1 },
                new AudioListener { Weight = float.NaN },
            }
        )
        {
            AudioException refused = AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
                Audio.Audio.SetListener(0, value)
            );
            Assert.Equal(
                "invalid audio parameter listener: pose must be finite with nonparallel orientation axes; "
                    + "volume and weight must be finite and nonnegative",
                refused.Message
            );
        }
        foreach (int index in new[] { -1, 8, int.MaxValue })
        {
            AudioExceptionTests.Refused(AudioError.InvalidParameter, () => Audio.Audio.SetListener(index, null));
            AudioExceptionTests.Refused(AudioError.InvalidParameter, () => Audio.Audio.GetListener(index));
        }
    }

    [Fact]
    public void SelectionMarshalsZeroMaskSeparatelyFromAnUnspecifiedOverride()
    {
        var defaults = new AudioListenerSelection();
        Assert.Equal(byte.MaxValue, defaults.Mask);
        Assert.Equal(AudioListenerBlend.Nearest, defaults.Blend);
        Assert.Equal(0u, FfiAudioPlayOptions.From(default).Flags);
        var options = FfiAudioPlayOptions.From(
            new AudioPlayOptions { Listeners = new(0, AudioListenerBlend.Weighted) }
        );
        Assert.Equal((uint)FfiAudioPlayOptionFlags.Listeners, options.Flags);
        Assert.Equal(0, options.ListenerMask);
        Assert.Equal(1, options.ListenerBlend);
        Assert.Equal(105, Marshal.OffsetOf<FfiAudioPlayOptions>(nameof(FfiAudioPlayOptions.ListenerMask)).ToInt32());
        Assert.Equal(106, Marshal.OffsetOf<FfiAudioPlayOptions>(nameof(FfiAudioPlayOptions.ListenerBlend)).ToInt32());
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            FfiAudioPlayOptions.From(new AudioPlayOptions { Listeners = new(1, (AudioListenerBlend)2) })
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
        {
            var voice = default(AudioVoice);
            voice.Listeners = new(1, (AudioListenerBlend)255);
        });
    }

    [Fact]
    public void EventListenerOverridesValidateBeforeNativeAccess()
    {
        var instance = new AudioEventInstance(42);
        var invalid = new AudioListenerSelection(1, (AudioListenerBlend)255);
        Assert.Throws<ArgumentOutOfRangeException>(() => instance.Listeners = invalid);
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            Audio.Audio.PlayEvent(null!, new AudioEventPlayOptions { Listeners = invalid })
        );
        new AudioEventPlayOptions { Listeners = new(0, AudioListenerBlend.Weighted) }.Validate();
        Assert.Throws<InvalidOperationException>(() => instance.Listeners);
        Assert.Throws<InvalidOperationException>(() => instance.EffectiveListeners);
        Assert.Throws<InvalidOperationException>(() => instance.Listeners = null);
        Assert.Throws<InvalidOperationException>(() => instance.Listeners = new(0, AudioListenerBlend.Nearest));
    }

    [Fact]
    public void ListenerOperationsRequireAnAudioWorldAndValidVoice()
    {
        Assert.Equal(8, Audio.Audio.MaxReverbBuses);
        Assert.Equal(8, Audio.Audio.MaxListeners);
        Assert.Throws<InvalidOperationException>(() => Audio.Audio.GetListener(0));
        Assert.Throws<InvalidOperationException>(() => Audio.Audio.Listeners);
        Assert.Throws<InvalidOperationException>(() => Audio.Audio.SetListener(7, new AudioListener()));
        Assert.Throws<InvalidOperationException>(() => Audio.Audio.SetListener(7, null));
        Assert.Throws<InvalidOperationException>(() => default(AudioVoice).Listeners);
        Assert.Throws<InvalidOperationException>(() =>
        {
            var voice = new AudioVoice(12);
            voice.Listeners = new();
        });
    }

    [Fact]
    public void ZoneFiltersRequireAListenerSlotAndAnAudioWorld()
    {
        var filter = new ListenerZoneFilter(AudioGeometryDimension.TwoD, 0b101);
        foreach (int index in new[] { -1, 8, int.MaxValue })
        {
            AudioExceptionTests.Refused(AudioError.InvalidParameter, () => Audio.Audio.GetListenerZoneFilter(index));
            AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
                Audio.Audio.SetListenerZoneFilter(index, filter)
            );
        }
        Assert.Throws<InvalidOperationException>(() => Audio.Audio.GetListenerZoneFilter(7));
        Assert.Throws<InvalidOperationException>(() => Audio.Audio.SetListenerZoneFilter(7, filter));
    }

    [Fact]
    public void ListenerZoneLayersAndRoomPortalComponentsValidateBeforeNativeAccess()
    {
        var entity = new Entity(1);
        var listener3D = new AudioListener3D(entity);
        var listener2D = new AudioListener2D(entity);
        Assert.Throws<InvalidOperationException>(() => listener3D.ZoneLayers);
        Assert.Throws<InvalidOperationException>(() => listener3D.ZoneLayers = new ZoneLayerMask(0b10));
        Assert.Throws<InvalidOperationException>(() => listener2D.ZoneLayers);
        Assert.Throws<InvalidOperationException>(() => listener2D.ZoneLayers = new ZoneLayerMask(0b01));

        var room = new AudioRoom(entity);
        Assert.Throws<ArgumentOutOfRangeException>(() => room.RoomToneVolume = -0.1f);
        Assert.Throws<ArgumentOutOfRangeException>(() => room.RoomToneVolume = float.NaN);
        Assert.Throws<InvalidOperationException>(() => room.Name);
        Assert.Throws<InvalidOperationException>(() => room.Validate());

        var portal = new AudioPortal(entity);
        Assert.Throws<ArgumentOutOfRangeException>(() => portal.Openness = -0.01f);
        Assert.Throws<ArgumentOutOfRangeException>(() => portal.Openness = 1.01f);
        Assert.Throws<ArgumentOutOfRangeException>(() => portal.Openness = float.NaN);
        Assert.Throws<InvalidOperationException>(() => portal.Name);
        Assert.Throws<InvalidOperationException>(() => portal.Validate());
    }
}
