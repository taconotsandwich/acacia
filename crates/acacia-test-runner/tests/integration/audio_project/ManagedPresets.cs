using Acacia.Engine;
using Acacia.Testing;

internal static class ManagedPresets
{
    internal static async Task Check(TestContext test, AudioVoice voice)
    {
        AudioBank bank = AudioBanks.Create("managed-presets");
        using var impulse = AudioClipAsset.Buffered([0.25f], channels: 1);
        try {
            voice.ApplyPreset(new AudioVoicePreset {
                Effects = [new AudioEffectPreset(AudioEffectType.Gain) {
                    Parameters = [new AudioEffectParameter(0, -6.0206f)],
                }],
            });
            AudioEffect old = voice.GetEffect(0);
            Signal(Audio.Render(64), 0.5);
            voice.ApplyPreset(Convolution("project://assets/audio/missing-preset-impulse.wav"));
            Expect.Equal(AudioEffectLoadState.Loading, voice.PresetLoadState);
            Signal(Audio.Render(64), 0.5);
            await FinishLoading(test, voice);
            Expect.Equal(AudioEffectLoadState.Failed, voice.PresetLoadState);
            Expect.True(voice.PresetLoadError.Length > 0);
            Expect.Near(-6.0206, old.GetParameter(0), 0.00001);
            Signal(Audio.Render(64), 0.5);

            bank.Insert("room", impulse.Asset);
            voice.ApplyPreset(Convolution(bank.AssetReference("room")));
            Expect.Equal(AudioEffectLoadState.Loading, voice.PresetLoadState);
            Signal(Audio.Render(64), 0.5);
            await FinishLoading(test, voice);
            Expect.Equal(AudioEffectLoadState.Ready, voice.PresetLoadState);
            Expect.Equal("", voice.PresetLoadError);
            Audio.Render(4096);
            Signal(Audio.Render(64), 0.25);
            bool oldHandleRejected = false;
            try { old.GetParameter(0); }
            catch (InvalidOperationException) { oldHandleRejected = true; }
            Expect.True(oldHandleRejected);
            test.Observe("managed_presets", new Dictionary<string, object?> {
                ["failure_preserves_audio"] = true,
                ["failure_preserves_handle"] = true,
                ["loading_preserves_audio"] = true,
                ["complete_chain_rendered"] = true,
                ["retired_handle_rejected"] = true,
            });
        }
        finally {
            voice.ApplyPreset(new AudioVoicePreset());
            Audio.Render(256);
            bank.Unload();
        }
    }

    private static AudioVoicePreset Convolution(string key) => new() {
        Effects = [new AudioEffectPreset(AudioEffectType.ConvolutionReverb) {
            ImpulseResponse = key,
            Parameters = [new AudioEffectParameter(0, 1), new AudioEffectParameter(1, 0)],
        }],
    };

    private static async Task FinishLoading(TestContext test, AudioVoice voice)
    {
        for (int frame = 0; frame < 16 && voice.PresetLoadState == AudioEffectLoadState.Loading; frame++)
            await test.Wait.Frames(1);
        Expect.True(voice.PresetLoadState != AudioEffectLoadState.Loading);
    }

    private static void Signal(float[] samples, double gain)
    {
        for (int index = 0; index < samples.Length; index++)
            Expect.Near((index % 2 == 0 ? 0.125 : -0.25) * gain, samples[index], 0.00001);
    }
}
