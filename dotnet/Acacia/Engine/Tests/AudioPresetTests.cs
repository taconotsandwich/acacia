using System.Runtime.InteropServices;
using Acacia.Engine.Audio;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class AudioPresetTests
{
    [Fact]
    public void RegisteredPresetsOwnNamesAndAllTypedParameterPayloads()
    {
        byte[] data = [2, 7, 9];
        AudioEffectParameter[] parameters =
        [
            new(0, 2f),
            new(1, 3),
            new(2, true),
            new(3, new AudioEffectParameterValue.Data(data)),
        ];
        var preset = new AudioPreset
        {
            Effects = [new AudioEffectPreset("gain/音楽") { Parameters = parameters, Bypass = true }],
        };
        using var scope = new AudioPresetScope(preset);
        Array.Fill(data, (byte)0);
        parameters[0] = new(0, 99f);
        var value = Marshal.PtrToStructure<FfiAudioPreset>(scope.Pointer);
        var effect = Marshal.PtrToStructure<FfiAudioEffectPreset>(value.Effects);
        Assert.Equal((byte)AudioEffectKind.Custom, effect.Kind);
        Assert.Equal(1, effect.Bypass);
        byte[] name = new byte[effect.ProcessorLength];
        Marshal.Copy(effect.Processor, name, 0, name.Length);
        Assert.Equal("gain/音楽", System.Text.Encoding.UTF8.GetString(name));
        FfiAudioEffectParameterValueView[] values = new FfiAudioEffectParameterValueView[4];
        for (int index = 0; index < values.Length; index++)
            values[index] = Marshal
                .PtrToStructure<FfiAudioEffectParameter>(
                    effect.Parameters + index * Marshal.SizeOf<FfiAudioEffectParameter>()
                )
                .Value;
        Assert.Equal(0u, values[0].Kind);
        Assert.Equal(2f, values[0].FloatValue);
        Assert.Equal(1u, values[1].Kind);
        Assert.Equal(3, values[1].IntValue);
        Assert.Equal(2u, values[2].Kind);
        Assert.Equal(1, values[2].BoolValue);
        Assert.Equal(3u, values[3].Kind);
        byte[] copied = new byte[values[3].DataLen];
        Marshal.Copy(values[3].Data, copied, 0, copied.Length);
        Assert.Equal(new byte[] { 2, 7, 9 }, copied);
    }

    [Theory]
    [InlineData("")]
    [InlineData("  ")]
    [InlineData("bad\0name")]
    public void RegisteredPresetsRejectInvalidNames(string name)
    {
        Assert.Equal(
            "invalid audio parameter native audio processor: processor name must contain 1..256 bytes without NUL",
            AudioExceptionTests
                .Refused(AudioError.InvalidParameter, () =>
                    new AudioPresetScope(new AudioPreset { Effects = [new AudioEffectPreset(name)] })
                )
                .Message
        );
    }

    [Fact]
    public void PresetsRejectOversizedPayloadsAndWrongBuiltinValueTypes()
    {
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            new AudioPresetScope(new AudioPreset { Effects = [new AudioEffectPreset(new string('音', 86))] })
        );
        Assert.Equal(
            "invalid audio parameter effect preset: parameter data exceeds the supported byte limit",
            AudioExceptionTests
                .Refused(AudioError.InvalidParameter, () =>
                    new AudioPresetScope(
                        new AudioPreset
                        {
                            Effects =
                            [
                                new AudioEffectPreset("custom")
                                {
                                    Parameters = [new(0, new AudioEffectParameterValue.Data(new byte[65_537]))],
                                },
                            ],
                        }
                    )
                )
                .Message
        );
        Assert.Equal(
            "invalid audio parameter effect parameter: parameter type mismatch, non-finite value, or oversized data",
            AudioExceptionTests
                .Refused(AudioError.InvalidParameter, () =>
                    new AudioPresetScope(
                        new AudioPreset
                        {
                            Effects = [new AudioEffectPreset(AudioEffectKind.Gain) { Parameters = [new(0, true)] }],
                        }
                    )
                )
                .Message
        );
    }

    [Fact]
    public void BusPresetQueriesReportUnavailableNativeMixers()
    {
        Assert.Equal(
            "invalid audio parameter bus preset: invalid send, routing cycle or capacity exhausted",
            AudioExceptionTests
                .Refused(AudioError.InvalidParameter, () =>
                    AudioMixer.MasterBus.ApplyPreset(
                        new AudioPreset { Sends = new[] { new AudioVoiceSend(AudioBusId.Music, float.NaN) } }
                    )
                )
                .Message
        );
        if (
            !NativeFfiFixture.IsAvailable(
                "audio-bus-preset-loading",
                "acacia_audio_bus_get_preset_load_state",
                "acacia_audio_bus_get_preset_error",
                "acacia_audio_bus_apply_preset"
            )
        )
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
        if (
            !NativeFfiFixture.IsAvailable(
                "audio-preset-loading",
                "acacia_audio_voice_get_preset_load_state",
                "acacia_audio_voice_get_preset_error"
            )
        )
            return;
        var voice = new AudioVoice(1);
        Assert.Throws<InvalidOperationException>(() => voice.PresetLoadState);
        Assert.Throws<InvalidOperationException>(() => voice.PresetLoadError);
    }

    [Fact]
    public void EmptyModulatorSlotsPreserveTheIndicesOfLaterSlots()
    {
        var modulator = new AudioRandomModulator(0.25f, 0.5f, 2, 123) { Target = new AudioModulationTarget.PlaybackRate() };
        using var scope = new AudioPresetScope(new AudioPreset { Modulators = [null, modulator] });
        var preset = Marshal.PtrToStructure<FfiAudioPreset>(scope.Pointer);
        Assert.Equal(2u, preset.ModulatorCount);
        Assert.Null(AudioModulator.FromNative(Marshal.PtrToStructure<FfiAudioModulator>(preset.Modulators)));
        Assert.Equal(
            modulator,
            AudioModulator.FromNative(
                Marshal.PtrToStructure<FfiAudioModulator>(preset.Modulators + Marshal.SizeOf<FfiAudioModulator>())
            )
        );
    }

    [Fact]
    public void MultibandPresetMarshalsTheHighBandControls()
    {
        using var scope = new AudioPresetScope(
            new AudioPreset
            {
                Effects = new[]
                {
                    new AudioEffectPreset(AudioEffectKind.MultibandDynamics)
                    {
                        Sidechain = AudioBusId.Master,
                        Parameters = new[]
                        {
                            new AudioEffectParameter((int)AudioMultibandDynamicsParam.HighUpperRatio, 4f),
                            new AudioEffectParameter((int)AudioMultibandDynamicsParam.HighGainDb, -6f),
                        },
                    },
                },
            }
        );
        var preset = Marshal.PtrToStructure<FfiAudioPreset>(scope.Pointer);
        var effect = Marshal.PtrToStructure<FfiAudioEffectPreset>(preset.Effects);
        Assert.Equal(25, effect.Kind);
        Assert.Equal(1, effect.HasSidechain);
        Assert.Equal(0u, effect.Sidechain);
        Assert.Equal(2u, effect.ParameterCount);
        var ratio = Marshal.PtrToStructure<FfiAudioEffectParameter>(effect.Parameters);
        var gain = Marshal.PtrToStructure<FfiAudioEffectParameter>(
            effect.Parameters + Marshal.SizeOf<FfiAudioEffectParameter>()
        );
        Assert.Equal(17u, ratio.Index);
        Assert.Equal(4f, ratio.Value.FloatValue);
        Assert.Equal(22u, gain.Index);
        Assert.Equal(-6f, gain.Value.FloatValue);
    }

    [Fact]
    public void PresetsDistinguishInternalDetectorsAndRejectUnsupportedExternalDetectors()
    {
        using var scope = new AudioPresetScope(
            new AudioPreset { Effects = [new AudioEffectPreset(AudioEffectKind.MultibandDynamics)] }
        );
        var preset = Marshal.PtrToStructure<FfiAudioPreset>(scope.Pointer);
        var effect = Marshal.PtrToStructure<FfiAudioEffectPreset>(preset.Effects);
        Assert.Equal(0, effect.HasSidechain);
        Assert.Throws<ArgumentException>(() =>
            new AudioPresetScope(
                new AudioPreset
                {
                    Effects = [new AudioEffectPreset(AudioEffectKind.Gain) { Sidechain = AudioBusId.Master }],
                }
            )
        );
    }

    [Fact]
    public void PresetMarshallingCopiesEffectsParametersSendsAndUtf8Keys()
    {
        var preset = new AudioPreset
        {
            Effects = new[]
            {
                new AudioEffectPreset(AudioEffectKind.ConvolutionReverb)
                {
                    Parameters = new[] { new AudioEffectParameter(0, 0.25f) },
                    Bypass = true,
                    ImpulseResponse = "room/音楽",
                },
            },
            Sends = new[] { new AudioVoiceSend(AudioBusId.Master, 0.5f, AudioSendTap.PreFader) },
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
        Assert.Equal((byte)AudioEffectKind.ConvolutionReverb, effect.Kind);
        Assert.Equal(1, effect.Bypass);
        Assert.Equal(1u, effect.ParameterCount);
        FfiAudioEffectParameter parameter = Marshal.PtrToStructure<FfiAudioEffectParameter>(effect.Parameters);
        Assert.Equal(0u, parameter.Index);
        Assert.Equal(0.25f, parameter.Value.FloatValue);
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
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            new AudioPresetScope(new AudioPreset { Effects = new[] { new AudioEffectPreset(AudioEffectKind.Custom) } })
        );
        Assert.Equal(
            "invalid audio parameter audio preset: at most eight effects, eight sends and eight modulators are "
                + "supported",
            AudioExceptionTests
                .Refused(AudioError.InvalidParameter, () =>
                    new AudioPresetScope(new AudioPreset { Effects = new AudioEffectPreset[9] })
                )
                .Message
        );
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            new AudioPresetScope(new AudioPreset { Sends = new AudioVoiceSend[9] })
        );
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            new AudioPresetScope(new AudioPreset { Modulators = new AudioModulator[9] })
        );
        foreach (
            (AudioEffectParameter[] parameters, string reason) in new (AudioEffectParameter[], string)[]
            {
                (new[] { new AudioEffectParameter(64, 0) }, "parameter index must be below 64"),
                (new[] { new AudioEffectParameter(0, float.NaN) }, "float parameters must be finite"),
                (new AudioEffectParameter[65], "at most 64 parameter edits are supported"),
            }
        )
            Assert.Equal(
                $"invalid audio parameter effect preset: {reason}",
                AudioExceptionTests
                    .Refused(AudioError.InvalidParameter, () =>
                        new AudioPresetScope(
                            new AudioPreset
                            {
                                Effects = new[]
                                {
                                    new AudioEffectPreset(AudioEffectKind.Gain) { Parameters = parameters },
                                },
                            }
                        )
                    )
                    .Message
            );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new AudioPresetScope(
                new AudioPreset
                {
                    Effects = new[]
                    {
                        new AudioEffectPreset(AudioEffectKind.Gain)
                        {
                            Parameters = new[] { new AudioEffectParameter(-1, 0) },
                        },
                    },
                }
            )
        );
        Assert.Equal(
            "invalid audio parameter send level: must be finite and non-negative",
            AudioExceptionTests
                .Refused(AudioError.InvalidParameter, () =>
                    new AudioPresetScope(
                        new AudioPreset { Sends = new[] { new AudioVoiceSend(AudioBusId.Master, float.NaN) } }
                    )
                )
                .Message
        );
        Assert.Throws<InvalidOperationException>(() => default(AudioVoice).ApplyPreset(new AudioPreset()));
    }
}
