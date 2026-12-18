using Acacia.Engine;
using Acacia.Engine.Audio;
using Acacia.Testing;

public sealed class ManagedHdr
{
    private const float Level = 0.25f;

    [AcaciaTest(Fixture = "assets/worlds/audio.acacia", MaxFrames = 30,
        Tags = new[] { "audio", "abi" })]
    public void WindowReadsBackAsRenderedGain(TestContext test)
    {
        // A voice at full volume sits 12 dB over this window, and a ratio of
        // four holds 9 dB of that. The level comes from the voice's controls.
        float held = Level * MathF.Pow(10f, -9f / 20f);
        using var clip = AudioClipAsset.Buffered(Enumerable.Repeat(Level, 1024).ToArray(), channels: 1);
        AudioBus master = AudioMixer.MasterBus;
        AudioVoice voice = Audio.Play(clip.Asset, new AudioPlayOptions {
            Looping = true, MixMatrix = new AudioChannelMixMatrix(1, 2, [1f, 1f]),
        });
        try {
            Signal(Audio.Render(64), Level);
            Audio.SetBusHdr(master, new AudioHdrConfig {
                ThresholdDb = -12f, Ratio = 4f, AttackSeconds = 0f, ReleaseSeconds = 0f,
            });
            Audio.Render(64);
            Signal(Audio.Render(64), held);
            bool refused = false;
            try { Audio.SetBusHdr(master, new AudioHdrConfig { Ratio = 0.5f }); }
            catch (InvalidOperationException) { refused = true; }
            Expect.IsTrue(refused);
            Signal(Audio.Render(64), held);
            Audio.SetBusHdr(master, null);
            Audio.Render(64);
            Signal(Audio.Render(64), Level);
            test.Observe("bus_hdr", new Dictionary<string, object?> {
                ["window_rendered"] = true, ["refused_window_kept"] = true, ["cleared_rendered"] = true,
            });
        }
        finally {
            Audio.SetBusHdr(master, null);
            voice.Stop();
            Audio.Render(256);
        }
    }

    private static void Signal(float[] samples, float expected)
    {
        Expect.IsTrue(samples.Length > 0);
        foreach (float sample in samples) Expect.Near(expected, sample, 0.00001);
    }
}
