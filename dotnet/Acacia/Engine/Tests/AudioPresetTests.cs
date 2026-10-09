using System.Runtime.InteropServices;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class AudioPresetTests
{
    [Fact]
    public void BusPresetQueriesReportUnavailableNativeMixers()
    {
        if (!NativeFfiFixture.IsAvailable("audio-bus-preset-loading",
                "acacia_audio_bus_get_preset_load_state", "acacia_audio_bus_get_preset_error",
                "acacia_audio_bus_apply_preset"))
            return;
        AudioBus bus = AudioMixer.MasterBus;
        Assert.Throws<InvalidOperationException>(() => bus.PresetLoadState);
        Assert.Throws<InvalidOperationException>(() => bus.PresetLoadError);
        Assert.Throws<InvalidOperationException>(() => bus.ApplyPreset(new AudioPreset()));
    }

    [Fact]
    public void PresetLoadingQueriesReportUnavailableNativeVoices()
    {
        Assert.Throws<InvalidOperationException>(() => default(AudioVoice).PresetLoadState);
        Assert.Throws<InvalidOperationException>(() => default(AudioVoice).PresetLoadError);
        if (!NativeFfiFixture.IsAvailable("audio-preset-loading",
                "acacia_audio_voice_get_preset_load_state", "acacia_audio_voice_get_preset_error"))
            return;
        var voice = new AudioVoice(1);
        Assert.Throws<InvalidOperationException>(() => voice.PresetLoadState);
        Assert.Throws<InvalidOperationException>(() => voice.PresetLoadError);
    }

    [Fact]
    public void EmptyModulatorSlotsPreserveTheIndicesOfLaterSlots()
    {
        var modulator = new AudioRandomModulator(0.25f, 0.5f, 2, 123) { Target = AudioModulationTarget.PlaybackRate };
        using var scope = new AudioPresetScope(new AudioPreset { Modulators = [null, modulator] });
        var preset = Marshal.PtrToStructure<FfiAudioPreset>(scope.Pointer);
        Assert.Equal(2u, preset.ModulatorCount);
        Assert.Null(AudioModulator.FromNative(Marshal.PtrToStructure<FfiAudioModulator>(preset.Modulators)));
        Assert.Equal(modulator, AudioModulator.FromNative(Marshal.PtrToStructure<FfiAudioModulator>(preset.Modulators + Marshal.SizeOf<FfiAudioModulator>())));
    }

    [Fact]
    public void MultibandPresetMarshalsTheHighBandControls()
    {
        using var scope = new AudioPresetScope(new AudioPreset {
            Effects = new[] { new AudioEffectPreset(AudioEffectType.MultibandDynamics) {
                Parameters = new[] {
                    new AudioEffectParameter((int)AudioMultibandDynamicsParam.HighUpperRatio, 4f),
                    new AudioEffectParameter((int)AudioMultibandDynamicsParam.HighGainDb, -6f),
                },
            } },
        });
        var preset = Marshal.PtrToStructure<FfiAudioPreset>(scope.Pointer);
        var effect = Marshal.PtrToStructure<FfiAudioEffectPreset>(preset.Effects);
        Assert.Equal(25, effect.Kind);
        Assert.Equal(2u, effect.ParameterCount);
        var ratio = Marshal.PtrToStructure<FfiAudioEffectParameter>(effect.Parameters);
        var gain = Marshal.PtrToStructure<FfiAudioEffectParameter>(effect.Parameters + Marshal.SizeOf<FfiAudioEffectParameter>());
        Assert.Equal(17u, ratio.Index);
        Assert.Equal(4f, ratio.Value);
        Assert.Equal(22u, gain.Index);
        Assert.Equal(-6f, gain.Value);
    }

    [Fact]
    public void PresetMarshallingCopiesEffectsParametersSendsAndUtf8Keys()
    {
        var preset = new AudioPreset
        {
            Effects = new[] { new AudioEffectPreset(AudioEffectType.ConvolutionReverb)
            {
                Parameters = new[] { new AudioEffectParameter(0, 0.25f) },
                Bypass = true,
                ImpulseResponse = "room/音楽",
            } },
            Sends = new[] { new AudioVoiceSend(AudioBusId.Master, 0.5f, true) },
            Modulators = [new AudioAhdsrModulator(0.1f, 0.2f, 0.3f, 0.5f, 0.4f)],
        };
        using var scope = new AudioPresetScope(preset);
        FfiAudioPreset value = Marshal.PtrToStructure<FfiAudioPreset>(scope.Pointer);
        Assert.Equal(1u, value.EffectCount);
        Assert.Equal(1u, value.SendCount);
        Assert.Equal(1u, value.ModulatorCount);
        var modulator = Marshal.PtrToStructure<FfiAudioModulator>(value.Modulators);
        Assert.Equal(preset.Modulators[0], AudioModulator.FromNative(modulator));
        Assert.Equal(40, Marshal.SizeOf<FfiAudioPreset>());
        FfiAudioEffectPreset effect = Marshal.PtrToStructure<FfiAudioEffectPreset>(value.Effects);
        Assert.Equal((byte)AudioEffectType.ConvolutionReverb, effect.Kind);
        Assert.Equal(1, effect.Bypass);
        Assert.Equal(1u, effect.ParameterCount);
        FfiAudioEffectParameter parameter = Marshal.PtrToStructure<FfiAudioEffectParameter>(effect.Parameters);
        Assert.Equal(0u, parameter.Index);
        Assert.Equal(0.25f, parameter.Value);
        byte[] key = new byte[effect.ImpulseLength];
        Marshal.Copy(effect.Impulse, key, 0, key.Length);
        Assert.Equal("room/音楽", System.Text.Encoding.UTF8.GetString(key));
        FfiAudioVoiceSend send = Marshal.PtrToStructure<FfiAudioVoiceSend>(value.Sends);
        Assert.Equal(AudioBusId.Master.Value, send.Bus);
        Assert.Equal(0.5f, send.Level);
        Assert.Equal(1, send.PreFader);
        scope.Dispose();
        Assert.Equal(IntPtr.Zero, scope.Pointer);
    }

    [Fact]
    public void PresetsRejectInvalidEffectsCountsAndParameters()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => new AudioPresetScope(new AudioPreset { Effects = new[] { new AudioEffectPreset(AudioEffectType.Custom) } }));
        Assert.Throws<ArgumentException>(() => new AudioPresetScope(new AudioPreset { Effects = new AudioEffectPreset[9] }));
        Assert.Throws<ArgumentException>(() => new AudioPresetScope(new AudioPreset { Sends = new AudioVoiceSend[9] }));
        Assert.Throws<ArgumentException>(() => new AudioPresetScope(new AudioPreset { Modulators = new AudioModulator[9] }));
        Assert.Throws<ArgumentOutOfRangeException>(() => new AudioPresetScope(new AudioPreset { Effects = new[] { new AudioEffectPreset(AudioEffectType.Gain) { Parameters = new[] { new AudioEffectParameter(-1, 0) } } } }));
        Assert.Throws<ArgumentOutOfRangeException>(() => new AudioPresetScope(new AudioPreset { Sends = new[] { new AudioVoiceSend(AudioBusId.Master, float.NaN) } }));
        Assert.Throws<InvalidOperationException>(() => default(AudioVoice).ApplyPreset(new AudioPreset()));
    }
}
