using System.Numerics;
using System.Runtime.InteropServices;
using Acacia.Engine.Audio;
using Xunit;

namespace Acacia.Engine.Tests;

public class AudioApiTests
{
    [Fact]
    public void VoicePlacementAndKeyOffRejectInvalidInputsBeforeNativeCalls()
    {
        var voice = default(AudioVoice);
        Assert.Throws<InvalidOperationException>(() => voice.KeyOff());
        Assert.Throws<InvalidOperationException>(() => voice.SetPlacement(AudioPlacement.At3D(Vector3.Zero)));
        Assert.Throws<InvalidOperationException>(() => voice.SetPlacement(AudioPlacement.At2D(Vector2.Zero)));
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            AudioPlacement.At3D(new Vector3(float.NaN, 0f, 0f))
        );
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            AudioPlacement.At2D(new Vector2(0f, float.PositiveInfinity))
        );
        Assert.Throws<ArgumentException>(() => voice.SetPlacement(default));
        Assert.Throws<InvalidOperationException>(() => voice.SetPlacement(AudioPlacement.Attached3D(default)));
        Assert.Throws<InvalidOperationException>(() => voice.SetPlacement(AudioPlacement.Attached2D(default)));
    }

    [Fact]
    public void AudioBusIds_MatchDefaultMixerLayout()
    {
        Assert.Equal(0u, AudioBusId.Master.Value);
        Assert.Equal(1u, AudioBusId.Music.Value);
        Assert.Equal(2u, AudioBusId.Sfx.Value);
        Assert.Equal(3u, AudioBusId.Voice.Value);
        Assert.Equal(4u, AudioBusId.UI.Value);
    }

    [Fact]
    public void AudioMixer_DefaultBusHandlesUseTypedIds()
    {
        Assert.Equal(AudioBusId.Master, AudioMixer.MasterBus.Id);
        Assert.Equal(AudioBusId.Music, AudioMixer.MusicBus.Id);
        Assert.Equal(AudioBusId.Sfx, AudioMixer.SfxBus.Id);
        Assert.Equal(AudioBusId.Voice, AudioMixer.VoiceBus.Id);
        Assert.Equal(AudioBusId.UI, AudioMixer.UIBus.Id);
        Assert.Equal(AudioMixer.SfxBus, AudioMixer.GetBus(AudioBusId.Sfx));
        Assert.Equal(AudioMixer.MasterBus, default);
    }

    [Fact]
    public void Priority_UnsetIsTheDefaultOne()
    {
        Assert.Equal((byte)128, default(AudioPriority).Value);
        Assert.Equal(default, new AudioPriority(128));
        Assert.Equal((byte)0, new AudioPriority(0).Value);
        Assert.Equal((byte)255, new AudioPriority(255).Value);
        Assert.Equal("AudioPriority { Value = 10 }", new AudioPriority(10).ToString());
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
        FfiAudioPlayOptions ffi = FfiAudioPlayOptions.From(
            new AudioPlayOptions
            {
                Bus = AudioBusId.Sfx,
                Volume = 0.5f,
                Looping = false,
            }
        );

        Assert.True(((FfiAudioPlayOptionFlags)ffi.Flags).HasFlag(FfiAudioPlayOptionFlags.Bus));
        Assert.True(((FfiAudioPlayOptionFlags)ffi.Flags).HasFlag(FfiAudioPlayOptionFlags.Volume));
        Assert.True(((FfiAudioPlayOptionFlags)ffi.Flags).HasFlag(FfiAudioPlayOptionFlags.Looping));
        Assert.False(((FfiAudioPlayOptionFlags)ffi.Flags).HasFlag(FfiAudioPlayOptionFlags.PlaybackRate));
        Assert.Equal(AudioBusId.Sfx.Value, ffi.BusId);
        Assert.Equal(0.5f, ffi.Volume);
        Assert.Equal(0, ffi.Looping);
    }

    [Fact]
    public void FfiAudioPlayOptions_InvalidValues_ThrowBeforeNativeCall()
    {
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            FfiAudioPlayOptions.From(new AudioPlayOptions { Volume = float.NaN })
        );
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            FfiAudioPlayOptions.From(new AudioPlayOptions { Volume = -0.01f })
        );
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            FfiAudioPlayOptions.From(new AudioPlayOptions { PlaybackRate = 0f })
        );
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            FfiAudioPlayOptions.From(new AudioPlayOptions { Pan = 1.01f })
        );
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            FfiAudioPlayOptions.From(new AudioPlayOptions { StartTime = -0.01f })
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            FfiAudioPlayOptions.From(
                new AudioPlayOptions { FadeIn = new AudioFade { Seconds = float.PositiveInfinity } }
            )
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            FfiAudioPlayOptions.From(
                new AudioPlayOptions
                {
                    Attenuation = new AudioAttenuation
                    {
                        MinDistance = 0f,
                        MaxDistance = 100f,
                        Mode = AudioAttenuationMode.InverseSquared,
                    },
                }
            )
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            FfiAudioPlayOptions.From(
                new AudioPlayOptions
                {
                    Attenuation = new AudioAttenuation
                    {
                        MinDistance = 10f,
                        MaxDistance = 10f,
                        Mode = AudioAttenuationMode.InverseSquared,
                    },
                }
            )
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            FfiAudioPlayOptions.From(
                new AudioPlayOptions
                {
                    Attenuation = new AudioAttenuation
                    {
                        MinDistance = 1f,
                        MaxDistance = 100f,
                        Mode = (AudioAttenuationMode)255,
                    },
                }
            )
        );
    }

    [Fact]
    public void AudioFade_RejectsInvalidDurations()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioFade.Linear(-0.01f));
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioFade.Linear(float.NaN));
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioVoice.SecondsToMilliseconds(-0.01f));
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioVoice.SecondsToMilliseconds(float.PositiveInfinity));
    }

    [Fact]
    public void AudioVoice_EmptyHandleOperationsThrow()
    {
        var voice = default(AudioVoice);

        Assert.True(default(AudioVoiceId).IsEmpty);
        Assert.True(AudioVoiceId.Empty.IsEmpty);
        Assert.Equal(AudioPlaybackState.Invalid, voice.State);
        Assert.False(voice.IsValid);
        Assert.False(voice.IsPlaying);
        Assert.Throws<InvalidOperationException>(() => voice.Stop());
        Assert.Throws<InvalidOperationException>(() => voice.Pause());
        Assert.Throws<InvalidOperationException>(() => voice.Resume());
        Assert.Throws<InvalidOperationException>(() => voice.Volume);
        Assert.Throws<InvalidOperationException>(() => voice.Volume = 0.5f);
        Assert.Throws<InvalidOperationException>(() => voice.PlaybackRate);
        Assert.Throws<InvalidOperationException>(() => voice.PlaybackRate = 1.5f);
        Assert.Throws<InvalidOperationException>(() => voice.Pan);
        Assert.Throws<InvalidOperationException>(() => voice.Position);
        Assert.Throws<InvalidOperationException>(() => voice.Pan = 0.25f);
        Assert.Throws<InvalidOperationException>(() => voice.Seek(0f));
        Assert.Throws<InvalidOperationException>(() => voice.LoopRegion);
        Assert.Throws<InvalidOperationException>(() => voice.LoopRegion = null);
        Assert.Throws<InvalidOperationException>(() => voice.Looping);
        Assert.Throws<InvalidOperationException>(() => voice.Looping = true);
        Assert.Throws<InvalidOperationException>(() =>
            voice.StopAt(AudioScheduledTime.AtSample(0), AudioFade.Immediate)
        );
    }

    [Fact]
    public void AudioVoice_InvalidControlValuesThrowBeforeNativeCall()
    {
        var voice = new AudioVoice(42);

        Assert.Throws<ArgumentOutOfRangeException>(() => voice.Stop(float.NaN));
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () => voice.Stop(new AudioFade { Seconds = -1f }));
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () => voice.Volume = -0.01f);
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () => voice.PlaybackRate = 0f);
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () => voice.Pan = -1.01f);
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () => voice.Seek(-1f));
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () => voice.Seek(float.NaN));
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            voice.LoopRegion = new AudioLoopRegion(200, 100)
        );
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            voice.LoopRegion = new AudioLoopRegion(100, 100)
        );
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            voice.StopAt(AudioScheduledTime.AtSample(0), new AudioFade { Seconds = float.NaN })
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            voice.StopAt(AudioScheduledTime.AtSample(0), new AudioFade { Shape = (FadeShape)9 })
        );
    }

    [Fact]
    public void AudioVoice_TransportThrowsWithoutAWorld()
    {
        var voice = new AudioVoice(42);

        Assert.Throws<InvalidOperationException>(() => voice.Seek(0.5f));
        Assert.Throws<InvalidOperationException>(() => AudioMixer.SetLatencyCompensation(1024));
        Assert.Throws<InvalidOperationException>(() => AudioMixer.LatencyCompensation);
        Assert.Throws<InvalidOperationException>(() => voice.LoopRegion = new AudioLoopRegion(0, 10));
        Assert.Throws<InvalidOperationException>(() => voice.Looping);
        Assert.Throws<InvalidOperationException>(() =>
            voice.StopAt(AudioScheduledTime.AtSample(48_000), AudioFade.Linear(0.1f))
        );
    }

    [Fact]
    public void AudioVoice_KeepsTheNativeIdAndZeroIsEmpty()
    {
        var voice = new AudioVoice(7);

        Assert.False(voice.Id.IsEmpty);
        Assert.Equal(7u, voice.Id.Value);
        Assert.True(new AudioVoice(0).Id.IsEmpty);
    }

    [Fact]
    public void AudioGlobalAndMixerControls_RejectInvalidValuesBeforeNativeCall()
    {
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () => Audio.Audio.MasterVolume = -0.01f);
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () => Audio.Audio.MasterVolume = 1.01f);
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () => Audio.Audio.SpeedOfSound = 0f);
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () => Audio.Audio.SpeedOfSound = float.NaN);
        AudioExceptionTests.Refused(AudioError.InvalidEvent, () => Audio.Audio.RemoveConcurrency(" "));
        AudioBus master = AudioMixer.MasterBus;
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () => master.Volume = float.PositiveInfinity);
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () => master.Volume = -0.01f);
        Assert.Throws<ArgumentOutOfRangeException>(() => master.VolumeDb = float.NaN);
    }

    [Fact]
    public void AudioBusSoloRequiresAnAudioWorld()
    {
        Assert.Throws<InvalidOperationException>(() => AudioMixer.MasterBus.Soloed);
        Assert.Throws<InvalidOperationException>(() => AudioMixer.MasterBus.Cost);
        Assert.Throws<InvalidOperationException>(() => AudioMixer.MasterBus.ResetCost());
        Assert.Throws<InvalidOperationException>(() => Audio.Audio.ResetCosts());
        Assert.Throws<InvalidOperationException>(() => AudioMixer.ResetCosts());
        Assert.Throws<InvalidOperationException>(() => default(AudioEffect).ResetCost());
        AudioBus music = AudioMixer.MusicBus;
        Assert.Throws<InvalidOperationException>(() => music.Soloed = true);
    }

    [Fact]
    public void AudioSourcesAndListeners_RejectInvalidValuesBeforeNativeCall()
    {
        var entity = new Entity(1);
        var source3D = new AudioSource3D(entity);
        var source2D = new AudioSource2D(entity);
        var listener3D = new AudioListener3D(entity);
        var listener2D = new AudioListener2D(entity);

        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            source3D.Play(new AudioPlayOptions { Volume = float.NaN })
        );
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            source2D.Play(new AudioPlayOptions { Pan = 2f })
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => source3D.StopAll(-0.01f));
        Assert.Throws<ArgumentOutOfRangeException>(() => source2D.StopAll(float.NaN));
        Assert.Throws<ArgumentOutOfRangeException>(() => source3D.Volume = -0.01f);
        Assert.Throws<ArgumentOutOfRangeException>(() => source2D.Volume = float.NaN);
        Assert.Throws<ArgumentOutOfRangeException>(() => source3D.PlaybackRate = 0f);
        Assert.Throws<ArgumentOutOfRangeException>(() => source2D.PlaybackRate = float.PositiveInfinity);
        Assert.Throws<ArgumentOutOfRangeException>(() => source3D.Pan = 1.1f);
        Assert.Throws<ArgumentOutOfRangeException>(() => source2D.Pan = -1.1f);
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            source3D.Attenuation = new AudioAttenuation
            {
                MinDistance = 1f,
                MaxDistance = 0.5f,
                Mode = AudioAttenuationMode.Linear,
            }
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            source2D.Attenuation = new AudioAttenuation
            {
                MinDistance = 1f,
                MaxDistance = 10f,
                Mode = (AudioAttenuationMode)255,
            }
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => listener3D.Volume = -0.01f);
        Assert.Throws<ArgumentOutOfRangeException>(() => listener2D.Volume = float.NaN);
    }

    [Fact]
    public void AudioStaticPlayback_RejectsInvalidPositionsAndOptionsBeforeNativeCall()
    {
        var sound = new AudioClipAsset(AssetId.FromStableName("audio:test"), 1);

        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            Audio.Audio.Play(sound, new AudioPlayOptions { Volume = float.NaN })
        );
        Assert.Throws<ArgumentException>(() =>
            Audio.Audio.Play(sound, new AudioPlayOptions { Placement = default(AudioPlacement) })
        );
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            Audio.Audio.Spawn3D(sound, new AudioSpawnOptions { Playback = new AudioPlayOptions { PlaybackRate = 0f } })
        );
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            Audio.Audio.Spawn3D(sound, new AudioSpawnOptions { Placement = AudioPlacement.At2D(Vector2.Zero) })
        );
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            Audio.Audio.Spawn3D(
                sound,
                new AudioSpawnOptions
                {
                    Playback = new AudioPlayOptions { Placement = AudioPlacement.At3D(Vector3.Zero) },
                }
            )
        );
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            Audio.Audio.Spawn2D(sound, new AudioSpawnOptions { Playback = new AudioPlayOptions { Pan = 2f } })
        );
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            Audio.Audio.Spawn2D(sound, new AudioSpawnOptions { Placement = AudioPlacement.At3D(Vector3.Zero) })
        );
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            Audio.Audio.Spawn2D(
                sound,
                new AudioSpawnOptions
                {
                    Playback = new AudioPlayOptions { Placement = AudioPlacement.At2D(Vector2.Zero) },
                }
            )
        );
        var entity = new Entity(1);
        var source3D = new AudioSource3D(entity);
        Assert.Throws<ArgumentException>(() =>
            source3D.Play(new AudioPlayOptions { Placement = AudioPlacement.At3D(Vector3.Zero) })
        );
        var source2D = new AudioSource2D(entity);
        Assert.Throws<ArgumentException>(() =>
            source2D.Play(new AudioPlayOptions { Placement = AudioPlacement.At2D(Vector2.Zero) })
        );
    }

    [Fact]
    public void FadeShapes_MarshalAndRejectUndefinedValues()
    {
        AudioFade[] fades =
        [
            AudioFade.Linear(0.25f),
            AudioFade.EaseIn(0.25f),
            AudioFade.EaseOut(0.25f),
            AudioFade.SCurve(0.25f),
        ];
        for (int index = 0; index < fades.Length; index++)
        {
            FfiAudioPlayOptions options = FfiAudioPlayOptions.From(new AudioPlayOptions { FadeIn = fades[index] });
            Assert.Equal((byte)index, options.FadeInShape);
            Assert.Equal(0.25f, options.FadeInSeconds);
            Assert.Equal((uint)FfiAudioPlayOptionFlags.FadeIn, options.Flags);
        }
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            FfiAudioPlayOptions.From(new AudioPlayOptions { FadeIn = new AudioFade { Shape = (FadeShape)255 } })
        );
    }

    [Fact]
    public void FfiAudioPlayOptions_LayoutIsStable()
    {
        Assert.Equal(136, Marshal.SizeOf<FfiAudioPlayOptions>());
        Assert.Equal(24, Marshal.SizeOf<FfiAudioPlacement>());
        Assert.Equal(112, Marshal.OffsetOf<FfiAudioPlayOptions>(nameof(FfiAudioPlayOptions.Placement)).ToInt32());
        Assert.Equal(80, Marshal.OffsetOf<FfiAudioPlayOptions>(nameof(FfiAudioPlayOptions.LoopStart)).ToInt32());
        Assert.Equal(88, Marshal.OffsetOf<FfiAudioPlayOptions>(nameof(FfiAudioPlayOptions.LoopEnd)).ToInt32());
        Assert.Equal(0, Marshal.OffsetOf<FfiAudioPlayOptions>(nameof(FfiAudioPlayOptions.Flags)).ToInt32());
        Assert.Equal(4, Marshal.OffsetOf<FfiAudioPlayOptions>(nameof(FfiAudioPlayOptions.BusId)).ToInt32());
        Assert.Equal(8, Marshal.OffsetOf<FfiAudioPlayOptions>(nameof(FfiAudioPlayOptions.Volume)).ToInt32());
        Assert.Equal(12, Marshal.OffsetOf<FfiAudioPlayOptions>(nameof(FfiAudioPlayOptions.PlaybackRate)).ToInt32());
        Assert.Equal(16, Marshal.OffsetOf<FfiAudioPlayOptions>(nameof(FfiAudioPlayOptions.Pan)).ToInt32());
        Assert.Equal(20, Marshal.OffsetOf<FfiAudioPlayOptions>(nameof(FfiAudioPlayOptions.StartTime)).ToInt32());
        Assert.Equal(24, Marshal.OffsetOf<FfiAudioPlayOptions>(nameof(FfiAudioPlayOptions.Looping)).ToInt32());
        Assert.Equal(25, Marshal.OffsetOf<FfiAudioPlayOptions>(nameof(FfiAudioPlayOptions.Priority)).ToInt32());
        Assert.Equal(26, Marshal.OffsetOf<FfiAudioPlayOptions>(nameof(FfiAudioPlayOptions.AttenuationMode)).ToInt32());
        Assert.Equal(27, Marshal.OffsetOf<FfiAudioPlayOptions>(nameof(FfiAudioPlayOptions.FadeInShape)).ToInt32());
        Assert.Equal(28, Marshal.OffsetOf<FfiAudioPlayOptions>(nameof(FfiAudioPlayOptions.FadeInSeconds)).ToInt32());
        Assert.Equal(
            32,
            Marshal.OffsetOf<FfiAudioPlayOptions>(nameof(FfiAudioPlayOptions.AttenuationMinDistance)).ToInt32()
        );
        Assert.Equal(
            36,
            Marshal.OffsetOf<FfiAudioPlayOptions>(nameof(FfiAudioPlayOptions.AttenuationMaxDistance)).ToInt32()
        );
    }

    [Fact]
    public void MixerDiscoveryAndVca_ValidateInputsBeforeNativeCalls()
    {
        Assert.Throws<ArgumentException>(() => AudioMixer.GetBus(" "));
        Assert.Throws<ArgumentException>(() => AudioMixer.GetVca(""));
        var vca = new AudioVca(new AudioVcaId(1));
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () => vca.Volume = float.NaN);
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            vca.FadeVolumeTo(1f, new AudioFade { Shape = (FadeShape)255 })
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioMixer.MasterBus.GetPeakLevel(-1));
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioMixer.MasterBus.GetRmsLevel(-1));
    }

    [Fact]
    public unsafe void MixerNames_PreserveUtf8AndRejectAChangedLength()
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes("音楽/Ambient", "path");
        int Reader(uint id, IntPtr buffer, int capacity)
        {
            Assert.Equal(42u, id);
            if (capacity >= bytes.Length)
                bytes.CopyTo(new Span<byte>((void*)buffer, capacity));
            return bytes.Length;
        }
        Assert.Equal("音楽/Ambient", AudioInterop.ReadText(42, Reader));
        Assert.Throws<InvalidOperationException>(() =>
            AudioInterop.ReadText(0, (_, buffer, _) => buffer == IntPtr.Zero ? 2 : 3)
        );
    }

    [Fact]
    public void MixerDiscoveryLayouts_MatchTheNativeFieldOffsets()
    {
        Assert.Equal(16, Marshal.SizeOf<FfiAudioBusInfo>());
        Assert.Equal(12, Marshal.OffsetOf<FfiAudioBusInfo>(nameof(FfiAudioBusInfo.Flags)).ToInt32());
        Assert.Equal(516, Marshal.SizeOf<FfiAudioBusMeter>());
        Assert.Equal(4, Marshal.OffsetOf<FfiAudioBusMeter>(nameof(FfiAudioBusMeter.Peak)).ToInt32());
        Assert.Equal(260, Marshal.OffsetOf<FfiAudioBusMeter>(nameof(FfiAudioBusMeter.Rms)).ToInt32());
    }

    [Fact]
    public void CostLayouts_MatchTheNativeFieldOffsets()
    {
        Assert.Equal(200, Marshal.SizeOf<FfiAudioDiagnostics>());
        Assert.Equal(32, Marshal.OffsetOf<FfiAudioDiagnostics>(nameof(FfiAudioDiagnostics.RenderAvgMicros)).ToInt32());
        Assert.Equal(40, Marshal.OffsetOf<FfiAudioDiagnostics>(nameof(FfiAudioDiagnostics.RenderMaxMicros)).ToInt32());
        Assert.Equal(88, Marshal.OffsetOf<FfiAudioDiagnostics>(nameof(FfiAudioDiagnostics.RenderAvgPercent)).ToInt32());
        Assert.Equal(112, Marshal.OffsetOf<FfiAudioDiagnostics>(nameof(FfiAudioDiagnostics.StreamMaxMicros)).ToInt32());
        Assert.Equal(160, Marshal.OffsetOf<FfiAudioDiagnostics>(nameof(FfiAudioDiagnostics.StreamIoBytes)).ToInt32());
        Assert.Equal(168, Marshal.OffsetOf<FfiAudioDiagnostics>(nameof(FfiAudioDiagnostics.RenderWindow)).ToInt32());
        Assert.Equal(
            192,
            Marshal.OffsetOf<FfiAudioDiagnostics>(nameof(FfiAudioDiagnostics.StreamMeasurements)).ToInt32()
        );
        Assert.Equal(32, Marshal.SizeOf<FfiAudioCpuCost>());
        Assert.Equal(64, Marshal.SizeOf<FfiAudioBusCpuCost>());
        Assert.Equal(8, Marshal.OffsetOf<FfiAudioCpuCost>(nameof(FfiAudioCpuCost.MaxMicros)).ToInt32());
    }

    [Fact]
    public void AudioEffect_RejectsEmptyHandlesAndInvalidInputsBeforeNativeCalls()
    {
        var empty = default(AudioEffect);
        Assert.Throws<InvalidOperationException>(() => empty.Bus);
        Assert.Throws<InvalidOperationException>(() => empty.Kind);
        Assert.Throws<InvalidOperationException>(() => empty.LoadState);
        Assert.Throws<InvalidOperationException>(() => empty.LoadError);
        Assert.Throws<InvalidOperationException>(() => empty.Cost);
        Assert.Throws<InvalidOperationException>(() => empty.LatencyFrames);
        Assert.Throws<InvalidOperationException>(() => empty.Position);
        Assert.Throws<InvalidOperationException>(() => empty.Remove());
        Assert.Throws<InvalidOperationException>(() => empty.Sidechain);
        Assert.Throws<InvalidOperationException>(() => empty.SetSidechain(null));
        Assert.Throws<InvalidOperationException>(() => empty.Bypass = true);
        Assert.Throws<InvalidOperationException>(() =>
            empty.SetImpulseResponse(new AudioClipAsset(AssetId.FromStableName("audio:test"), 1))
        );
        var effect = new AudioEffect(new FfiAudioEffectHandle { Generation = 1, TargetId = AudioBusId.Master.Value });
        Assert.Throws<InvalidOperationException>(() => effect.Position);
        Assert.Equal(AudioMixer.MasterBus, effect.Bus);
        Assert.Equal(AudioEffectTargetKind.Bus, effect.TargetKind);
        Assert.Throws<InvalidOperationException>(() => effect.Voice);
        Assert.Throws<ArgumentException>(() => new AudioEffect(default));
        Assert.Throws<ArgumentException>(() =>
            new AudioEffect(new FfiAudioEffectHandle { Generation = 1, TargetKind = 255 })
        );
        Assert.NotEqual(
            effect,
            new AudioEffect(new FfiAudioEffectHandle { Generation = 2, TargetId = AudioBusId.Master.Value })
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => effect.SetParameter(-1, 0f));
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () => effect.SetParameter(0, float.NaN));
        Assert.Throws<ArgumentOutOfRangeException>(() => effect.GetParameter(-1));
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioMixer.MasterBus.AddEffect((AudioEffectKind)255));
        Assert.Throws<InvalidOperationException>(() => AudioMixer.MasterBus.AddEffect(AudioEffectKind.Normalize));
        Assert.Throws<InvalidOperationException>(() => AudioMixer.MasterBus.AddEffect(AudioEffectKind.Custom));
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioMixer.MasterBus.GetEffect(-1));
        Assert.Throws<ArgumentNullException>(() => effect.SetImpulseResponse(null!));
    }

    [Fact]
    public void VoiceEffects_ValidateOwnershipAndInputs()
    {
        var voice = default(AudioVoice);
        Assert.Throws<InvalidOperationException>(() => voice.EffectCount);
        Assert.Throws<InvalidOperationException>(() => voice.EffectLatencyFrames);
        Assert.Throws<InvalidOperationException>(() => voice.AddEffect(AudioEffectKind.Gain));
        Assert.Throws<ArgumentOutOfRangeException>(() => voice.AddEffect((AudioEffectKind)255));
        Assert.Throws<ArgumentOutOfRangeException>(() => voice.GetEffect(-1));
        Assert.Throws<InvalidOperationException>(() => voice.GetEffect(0));
        var effect = new AudioEffect(
            new FfiAudioEffectHandle
            {
                Generation = 5,
                TargetKind = 1,
                TargetId = 42,
                Slot = 2,
            }
        );
        Assert.Equal(AudioEffectTargetKind.Voice, effect.TargetKind);
        Assert.Equal(new AudioVoice(42), effect.Voice);
        Assert.Throws<InvalidOperationException>(() => effect.Bus);
        Assert.Throws<InvalidOperationException>(() => voice.GetSendLevel(AudioMixer.MasterBus));
    }

    [Fact]
    public void DefaultBusIdsMatchExpectedOrdinals()
    {
        Assert.Equal(0u, AudioBusId.Master.Value);
        Assert.Equal(1u, AudioBusId.Music.Value);
        Assert.Equal(2u, AudioBusId.Sfx.Value);
        Assert.Equal(3u, AudioBusId.Voice.Value);
        Assert.Equal(4u, AudioBusId.UI.Value);
    }

    [Fact]
    public void Routing_ValidatesSettingsAndConvertsTheNativeLayout()
    {
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            AudioMixer.MusicBus.SetSend(AudioMixer.SfxBus, float.NaN)
        );
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            AudioMixer.MusicBus.SetSend(AudioMixer.SfxBus, -0.1f)
        );
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            AudioMixer.MusicBus.SetSidechain(AudioMixer.SfxBus, new AudioSidechain { Ratio = 0.5f })
        );
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            AudioMixer.MusicBus.SetSidechain(
                AudioMixer.SfxBus,
                AudioSidechain.Default with
                {
                    ReleaseSeconds = float.NaN,
                }
            )
        );
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            AudioMixer.MusicBus.SetSidechain(
                AudioMixer.SfxBus,
                AudioSidechain.Default with
                {
                    AttackSeconds = float.MaxValue,
                }
            )
        );
        var value = AudioSidechain.Default.ToNative();
        Assert.Equal(-24f, value.ThresholdDb);
        Assert.Equal(4f, value.Ratio);
        Assert.Equal(0.01f, value.AttackSeconds);
        Assert.Equal(0.1f, value.ReleaseSeconds);
        Assert.Equal(16, Marshal.SizeOf<FfiAudioSidechain>());
        Assert.Equal(12, Marshal.OffsetOf<FfiAudioSidechain>(nameof(FfiAudioSidechain.ReleaseSeconds)).ToInt32());
    }

    [Fact]
    public void SpatialOptions_MarshalFieldsAndRejectInvalidInputs()
    {
        var cone = new AudioCone
        {
            InnerAngle = 30f,
            OuterAngle = 90f,
            OuterGain = 0.25f,
            Forward = Vector3.UnitX,
        };
        var ffi = FfiAudioPlayOptions.From(
            new AudioPlayOptions
            {
                Cone = cone,
                Occlusion = new AudioOcclusion { Occlusion = 0.4f, Obstruction = 0.6f },
            }
        );
        Assert.Equal((1u << 9) | (1u << 10), ffi.Flags);
        Assert.Equal(30f, ffi.ConeInnerAngle);
        Assert.Equal(90f, ffi.ConeOuterAngle);
        Assert.Equal(0.25f, ffi.ConeOuterGain);
        Assert.Equal(1f, ffi.ConeForwardX);
        Assert.Equal(0.4f, ffi.Occlusion);
        Assert.Equal(0.6f, ffi.Obstruction);
        Assert.Equal(24, Marshal.SizeOf<FfiAudioCone>());
        Assert.Equal(60, Marshal.SizeOf<FfiAudioSource>());
        Assert.Equal(48, Marshal.OffsetOf<FfiAudioSource>(nameof(FfiAudioSource.Tempo)).ToInt32());
        Assert.Equal(56, Marshal.OffsetOf<FfiAudioSource>(nameof(FfiAudioSource.TimeStretchQuality)).ToInt32());
        Assert.Equal(27, Marshal.OffsetOf<FfiAudioSource>(nameof(FfiAudioSource.ConeEnabled)).ToInt32());
        Assert.Equal(40, Marshal.OffsetOf<FfiAudioSource>(nameof(FfiAudioSource.Occlusion)).ToInt32());
        Assert.Equal(40, Marshal.OffsetOf<FfiAudioPlayOptions>(nameof(FfiAudioPlayOptions.ConeInnerAngle)).ToInt32());
        Assert.Equal(68, Marshal.OffsetOf<FfiAudioPlayOptions>(nameof(FfiAudioPlayOptions.Obstruction)).ToInt32());
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            FfiAudioPlayOptions.From(new AudioPlayOptions { Cone = cone with { Forward = Vector3.Zero } })
        );
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            FfiAudioPlayOptions.From(new AudioPlayOptions { Cone = cone with { OuterAngle = 10f } })
        );
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            FfiAudioPlayOptions.From(new AudioPlayOptions { Occlusion = new AudioOcclusion { Obstruction = 1.1f } })
        );
        Assert.Throws<InvalidOperationException>(() => default(AudioVoice).SetCone(null));
        Assert.Throws<InvalidOperationException>(() => default(AudioVoice).SetOcclusion(default));
        var entity = new Entity(1);
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            new AudioSource3D(entity).Cone = cone with { OuterGain = float.NaN }
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => new AudioSource2D(entity).Occlusion = -0.1f);
        Assert.Throws<ArgumentOutOfRangeException>(() => new AudioSource3D(entity).Obstruction = 1.1f);
    }

    [Fact]
    public void ClockAndScheduling_ValidateInputsAndPreserveFullSamplePrecision()
    {
        foreach (ulong sample in new ulong[] { 0, (1UL << 40) + 123 })
        {
            var ffi = FfiAudioPlayOptions.From(new AudioPlayOptions { StartAt = AudioScheduledTime.AtSample(sample) });
            Assert.Equal(1u << 11, ffi.Flags);
            Assert.Equal(sample, ffi.StartSample);
        }
        Assert.Equal(72, Marshal.OffsetOf<FfiAudioPlayOptions>(nameof(FfiAudioPlayOptions.StartSample)).ToInt32());
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            FfiAudioPlayOptions.From(
                new AudioPlayOptions { StartAt = AudioScheduledTime.AtSample(0), Quantize = Quantization.NextBeat }
            )
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => Quantization.NextBeatMultiple(0));
        Assert.Throws<ArgumentOutOfRangeException>(() => Quantization.NextNoteDivision(0));
        Assert.Equal(Quantization.Immediate, default(Quantization));
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () => AudioClock.Bpm = double.NaN);
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () => AudioClock.Bpm = 0);
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioClock.TimeSignature = (0, 4));
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioClock.TimeSignature = (3, 0));
    }

    [Fact]
    public void AudioClock_SubdivisionsAndLatencyGuardAndThrowWithoutAWorld()
    {
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            AudioClock.SubscribeSubdivision(Quantization.Immediate)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            AudioClock.SubscribeSubdivision(Quantization.NextBeatMultiple(0))
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            AudioClock.SubscribeSubdivision(Quantization.NextNoteDivision(0))
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioClock.QuantizeTo(Quantization.NextNoteDivision(0)));
        Assert.Throws<InvalidOperationException>(() =>
            AudioClock.SubscribeSubdivision(Quantization.NextDottedEighthNote)
        );
        Assert.Throws<InvalidOperationException>(() => AudioClock.SubscribeSubdivision(Quantization.NextTick));
        Assert.Throws<InvalidOperationException>(() =>
            AudioClock.SubscribeSubdivision(Quantization.NextNoteDivision(5))
        );
        Assert.Throws<InvalidOperationException>(() => AudioClock.DroppedNotices);
        Assert.Throws<InvalidOperationException>(() => AudioClock.SubscribeSubdivision(Quantization.NextSixteenthNote));
        Assert.Throws<InvalidOperationException>(() =>
            AudioClock.UnsubscribeSubdivision(Quantization.NextSixteenthNote)
        );
        Assert.Throws<InvalidOperationException>(() => AudioClock.Subdivisions);
        Assert.Throws<InvalidOperationException>(() => AudioClock.OutputLatencyFrames);
        Assert.Throws<InvalidOperationException>(() => AudioClock.OutputLatencySeconds);
    }

    [Fact]
    public void AudioClock_TickResolutionRejectsZeroAndReportsMissingRuntime()
    {
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () => AudioClock.TicksPerQuarterNote = 0);
        Assert.Throws<InvalidOperationException>(() => AudioClock.TicksPerQuarterNote);
        Assert.Throws<InvalidOperationException>(() => AudioClock.TicksPerQuarterNote = 480);
        Assert.Throws<InvalidOperationException>(() => AudioClock.TicksPerQuarterNote = ushort.MaxValue);
    }
}
