using Acacia.Engine;
using Acacia.Testing;

internal static class ManagedMultiband
{
    internal static void Check(TestContext test, AudioVoice background)
    {
        if (!background.IsValid)
            throw new InvalidOperationException("Multiband background voice was already invalid before the trial.");
        background.Pause();
        Audio.Render(256);
        try
        {
            // Keep the source alive through the voice and bus latency reads.
            var samples = new float[2048];
            samples[0] = 1f;
            samples[1] = -0.5f;
            using var clip = AudioClipAsset.Buffered(samples, channels: 2);
            foreach (bool bus in new[] { false, true })
            {
                float[] reference = Render(clip.Asset, bus, 0f);
                float[] delayed = Render(clip.Asset, bus, 5f);
                for (int i = 0; i < 480; i++) Expect.Equal(0f, delayed[i]);
                Expect.True(reference.Any(value => Math.Abs(value) > 0.01f));
                for (int i = 480; i < delayed.Length; i++)
                    Expect.Near(reference[i - 480], delayed[i], 0.00001);
            }
            test.Observe("multiband_lookahead", new Dictionary<string, object?> {
                ["latency_frames"] = 240,
                ["voice_and_bus_match_delayed_program"] = true,
            });
        }
        finally { if (background.IsValid) background.Resume(); }
    }

    private static float[] Render(AudioClipAsset clip, bool bus, float milliseconds)
    {
        var voice = Audio.Play(clip, new AudioPlayOptions {
            MixMatrix = new AudioChannelMixMatrix(2, 2, [1f, 0f, 0f, 1f]),
        });
        AudioEffect? effect = null;
        string stage = "create effect";
        try
        {
            effect = bus ? AudioMixer.MasterBus.AddEffect(AudioEffectType.MultibandDynamics)
                : voice.AddEffect(AudioEffectType.MultibandDynamics);
            stage = "set lookahead";
            int parameter = (int)AudioMultibandDynamicsParam.LookaheadMs;
            effect.Value.SetParameter(parameter, milliseconds);
            Expect.Near(milliseconds, effect.Value.GetParameter(parameter), 0.00001);
            stage = "render impulse";
            float[] rendered = Audio.Render(768);
            stage = "read effect latency";
            Expect.Equal((ulong)(milliseconds * 48), effect.Value.LatencyFrames);
            stage = "read voice latency";
            if (!bus) Expect.Equal((ulong)(milliseconds * 48), voice.EffectLatencyFrames);
            return rendered;
        }
        catch (Exception error)
        {
            throw new InvalidOperationException($"Multiband bus={bus} lookahead={milliseconds} stage={stage} voice={voice.Id} state={voice.State}: {error.Message}", error);
        }
        finally
        {
            if (bus || voice.IsValid) effect?.Remove();
            if (voice.IsValid) voice.Stop();
            Audio.Render(256);
        }
    }
}
