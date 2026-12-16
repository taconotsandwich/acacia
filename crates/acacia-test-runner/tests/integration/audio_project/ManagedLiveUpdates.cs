using Acacia.Engine;
using Acacia.Testing;

internal static class ManagedLiveUpdates
{
    internal static void Check(TestContext test, AudioVoice background)
    {
        background.Pause();
        Audio.Render(256);
        using var memory = AudioMemory.FromRuntime();
        using var oldClip = AudioClipAsset.Buffered(Enumerable.Repeat(0.125f, 16).ToArray(), channels: 1);
        using var newClip = AudioClipAsset.Buffered(Enumerable.Repeat(0.5f, 16).ToArray(), channels: 1);
        var bank = AudioBanks.Create("managed-live-update");
        AudioVoice? active = null;
        bool unloaded = false;
        try
        {
            bank.Insert("old", oldClip.Asset);
            bank.Insert("new", newClip.Asset);
            var options = new AudioSourceGraphOptions { TailSeconds = 0 };
            using var original = Definition(bank.AssetReference("old")).Prepare(memory, 48_000, options);
            var voice = Audio.Play(original, new AudioPlayOptions {
                MixMatrix = new AudioChannelMixMatrix(1, 2, [1f, 1f]),
            });
            active = voice;
            Signal(Audio.Render(4), 0.125f);
            var snapshot = AudioInspection.Capture();
            var inspected = snapshot.Voices.SingleOrDefault(item => item.Id == voice.Id)
                ?? throw new InvalidOperationException($"Graph voice {voice.Id} missing from inspection: {string.Join(',', snapshot.Voices.Select(item => item.Id))}");
            ulong graph = inspected.GraphId
                ?? throw new InvalidOperationException("Graph identity was not inspected");
            Expect.Equal(2, snapshot.BankAssets.Count(item => item.Bank == bank.Value));
            var asset = snapshot.BankAssets.SingleOrDefault(item => item.Bank == bank.Value && item.Name == "new")
                ?? throw new InvalidOperationException($"New clip missing from bank {bank.Value}");
            Expect.Equal(newClip.AssetRef.Id, asset.Id);
            Expect.Equal(AudioBankAssetKind.Clip, asset.Kind);
            Expect.Equal("new", asset.Name);
            var replacement = new AudioLiveEdit.GraphDefinition(voice.Id, graph,
                Definition(asset.Reference), snapshot.DspSample + 4, options: options);
            Expect.True(AudioInspection.Apply(replacement) is null);
            float[] changed = Audio.Render(8);
            Signal(changed.AsSpan(0, 8), 0.125f);
            Signal(changed.AsSpan(8), 0.5f);
            Expect.Throws<InvalidOperationException>(() => AudioInspection.Apply(
                new AudioLiveEdit.GraphValue(voice.Id, graph, "gain", new AudioGraphValue(0f), 0)));
            Signal(Audio.Render(4), 0.5f);
            var after = AudioInspection.Capture();
            var replaced = after.Voices.SingleOrDefault(item => item.Id == voice.Id)
                ?? throw new InvalidOperationException($"Replaced graph voice {voice.Id} missing from inspection: {string.Join(',', after.Voices.Select(item => item.Id))}");
            ulong current = replaced.GraphId!.Value;
            Expect.True(current != graph);
            Expect.True(AudioInspection.Apply(
                new AudioLiveEdit.GraphValue(voice.Id, current, "gain", new AudioGraphValue(0.5f), 0)) is null);
            bank.Unload();
            unloaded = true;
            Signal(Audio.Render(4), 0.25f);
            test.Observe("live_graph_updates", new Dictionary<string, object?> {
                ["definition_rendered"] = true, ["scheduled_sample"] = true,
                ["stale_graph_rejected"] = true, ["fresh_controls_rendered"] = true,
                ["detached_state_preserved"] = true,
            });
        }
        finally
        {
            if (active is { } voice) { voice.Stop(); Audio.Render(256); }
            if (!unloaded) bank.Unload();
            background.Resume();
        }
    }

    private static AudioSourceGraphDefinition Definition(string clip) => new AudioSourceGraphDefinition()
        .Node(1, AudioSourceGraphNode.Clip(clip, 1, looping: true))
        .Node(2, AudioSourceGraphNode.Input("gain", AudioGraphSignal.Float, new AudioGraphValue(1f)))
        .Node(3, AudioSourceGraphNode.Gain(1))
        .Connect(new(1, "audio"), new(3, "audio"))
        .Connect(new(2, "out"), new(3, "gain"))
        .Output("audio", new(3, "audio"));

    private static void Signal(ReadOnlySpan<float> samples, float expected)
    {
        Expect.True(!samples.IsEmpty);
        foreach (float sample in samples) Expect.Near(expected, sample, 0.00001);
    }
}
