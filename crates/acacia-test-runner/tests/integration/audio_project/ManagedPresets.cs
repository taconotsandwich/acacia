using Acacia.Engine;
using Acacia.Engine.Audio;
using Acacia.Testing;

internal static class ManagedPresets
{
    internal static async Task Check(TestContext test, AudioVoice voice)
    {
        AudioBank bank = AudioBanks.Create("managed-presets");
        using var impulse = RuntimeAudioClip.Buffered([0.25f], channels: 1);
        try {
            voice.ApplyPreset(new AudioPreset {
                Effects = [new AudioEffectPreset(AudioEffectKind.Gain) {
                    Parameters = [new AudioEffectParameter(0, -6.0206f)],
                }],
            });
            AudioEffect old = voice.GetEffect(0);
            Signal(Audio.Render(64), 0.5);
            voice.ApplyPreset(Convolution("project://assets/audio/missing-preset-impulse.wav"));
            Expect.IsTrue(voice.PresetLoadState is AudioEffectLoadState.Loading);
            Signal(Audio.Render(64), 0.5);
            await FinishLoading(test, voice);
            Expect.IsTrue(voice.PresetLoadState is AudioEffectLoadState.Failed);
            Expect.IsTrue(voice.PresetLoadState is AudioEffectLoadState.Failed { Error.Length: > 0 });
            Expect.Near(-6.0206, old.GetParameter(AudioGainParam.GainDb), 0.00001);
            Signal(Audio.Render(64), 0.5);

            bank.Insert("room", impulse.Asset);
            voice.ApplyPreset(Convolution(bank.AssetReference("room")));
            Expect.IsTrue(voice.PresetLoadState is AudioEffectLoadState.Loading);
            Signal(Audio.Render(64), 0.5);
            await FinishLoading(test, voice);
            Expect.IsTrue(voice.PresetLoadState is AudioEffectLoadState.Ready);
            Audio.Render(4096);
            Signal(Audio.Render(64), 0.25);
            bool oldHandleRejected = false;
            try { old.GetParameter(AudioGainParam.GainDb); }
            catch (InvalidOperationException) { oldHandleRejected = true; }
            Expect.IsTrue(oldHandleRejected);
            await InitialPlayback(test, voice, bank.AssetReference("room"));
            await BusPlayback(test, voice, bank.AssetReference("room"));
            test.Observe("managed_presets", new Dictionary<string, object?> {
                ["failure_preserves_audio"] = true,
                ["failure_preserves_handle"] = true,
                ["loading_preserves_audio"] = true,
                ["complete_chain_rendered"] = true,
                ["retired_handle_rejected"] = true,
                ["initial_silence"] = true,
                ["initial_position_preserved"] = true,
                ["initial_chain_rendered"] = true,
                ["bus_failure_preserves_audio_and_handle"] = true,
                ["bus_loading_preserves_audio"] = true,
                ["bus_complete_chain_rendered"] = true,
            });
        }
        finally {
            voice.ApplyPreset(new AudioPreset());
            Audio.Render(256);
            bank.Unload();
        }
    }

    private static async Task InitialPlayback(TestContext test, AudioVoice background, string key)
    {
        using var clip = RuntimeAudioClip.Buffered([0.125f, -0.25f]);
        background.Pause();
        AudioVoice? voice = null;
        try {
            voice = Audio.Play(clip.Asset, new AudioPlayOptions {
                Looping = true,
                Preset = Convolution(key),
                MixMatrix = new AudioChannelMixMatrix(2, 2, [1f, 0f, 0f, 1f]),
            });
            using var monitor = voice.Value.GetMonitor();
            Expect.IsTrue(voice.Value.PresetLoadState is AudioEffectLoadState.Loading);
            Expect.SequenceEqual(new float[128], Audio.Render(64));
            Expect.Equal(0.0, monitor.PositionSeconds);
            Expect.Equal(0.0, monitor.PlayedSeconds);
            await FinishLoading(test, voice.Value);
            Expect.IsTrue(voice.Value.PresetLoadState is AudioEffectLoadState.Ready);
            Audio.Render(4096);
            Signal(Audio.Render(64), 0.25);
            Expect.IsTrue(monitor.PlayedSeconds > 0);
        }
        finally {
            voice?.Stop();
            Audio.Render(256);
            background.Resume();
        }
    }

    private static AudioPreset Convolution(string key) => new() {
        Effects = [new AudioEffectPreset(AudioEffectKind.ConvolutionReverb) {
            ImpulseResponse = key,
            Parameters = [new AudioEffectParameter(0, 1f), new AudioEffectParameter(1, 0f)],
        }],
    };

    private static async Task BusPlayback(TestContext test, AudioVoice voice, string key)
    {
        voice.ApplyPreset(new AudioPreset());
        Audio.Render(256);
        AudioBus bus = AudioMixer.MasterBus;
        try {
            bus.ApplyPreset(new AudioPreset {
                Effects = [new AudioEffectPreset(AudioEffectKind.Gain) {
                    Parameters = [new AudioEffectParameter(0, -6.0206f)],
                }],
            });
            AudioEffect old = bus.GetEffect(0);
            Signal(Audio.Render(64), 0.5);
            bus.ApplyPreset(Convolution("project://assets/audio/missing-bus-preset-impulse.wav"));
            Expect.IsTrue(bus.PresetLoadState is AudioEffectLoadState.Loading);
            Signal(Audio.Render(64), 0.5);
            await FinishLoading(test, bus);
            Expect.IsTrue(bus.PresetLoadState is AudioEffectLoadState.Failed);
            Expect.IsTrue(bus.PresetLoadState is AudioEffectLoadState.Failed { Error.Length: > 0 });
            Expect.Near(-6.0206, old.GetParameter(AudioGainParam.GainDb), 0.00001);
            Signal(Audio.Render(64), 0.5);
            bus.ApplyPreset(Convolution(key));
            Signal(Audio.Render(64), 0.5);
            await FinishLoading(test, bus);
            Expect.IsTrue(bus.PresetLoadState is AudioEffectLoadState.Ready);
            Audio.Render(4096);
            Signal(Audio.Render(64), 0.25);
            bool retired = false;
            try { old.GetParameter(AudioGainParam.GainDb); }
            catch (InvalidOperationException) { retired = true; }
            Expect.IsTrue(retired);
        }
        finally {
            bus.ApplyPreset(new AudioPreset());
            Audio.Render(256);
        }
    }

    private static async Task FinishLoading(TestContext test, AudioBus bus)
    {
        for (int frame = 0; frame < 16 && bus.PresetLoadState is AudioEffectLoadState.Loading; frame++)
            await test.Wait.Frames(1);
        Expect.IsTrue(bus.PresetLoadState is not AudioEffectLoadState.Loading);
    }

    private static async Task FinishLoading(TestContext test, AudioVoice voice)
    {
        for (int frame = 0; frame < 16 && voice.PresetLoadState is AudioEffectLoadState.Loading; frame++)
            await test.Wait.Frames(1);
        Expect.IsTrue(voice.PresetLoadState is not AudioEffectLoadState.Loading);
    }

    private static void Signal(float[] samples, double gain)
    {
        for (int index = 0; index < samples.Length; index++)
            Expect.Near((index % 2 == 0 ? 0.125 : -0.25) * gain, samples[index], 0.00001);
    }
}
