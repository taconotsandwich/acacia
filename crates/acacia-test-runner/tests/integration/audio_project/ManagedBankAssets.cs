using Acacia.Engine;
using Acacia.Testing;

internal static class ManagedBankAssets
{
    internal static async Task Check(TestContext test, AudioVoice background)
    {
        ManagedAudioMemory.Check(test);
        await ManagedAudioMemory.CheckStreams(test);
        await ManagedAudioMemory.CheckSubscriptions(test, background);
        await ManagedRecordingMemory.Check(test, background);
        await ManagedCaptureMemory.Check(test);
        await ManagedAudioMemory.CheckOffline(test);
        using var clip = Assets.Load(Assets.Resolve<AudioClipAsset>("project://assets/audio/bank_tone.wav"));
        using var definition = Assets.Load(Assets.Resolve<AudioEventAsset>("project://assets/audio/bank_event.acaciadata"));
        using var snapshot = Assets.Load(Assets.Resolve<AudioSnapshotAsset>("project://assets/audio/managed_processor.acaciadata"));
        void ObserveLoad(string stage) => test.Observe("bank_asset_loading", new Dictionary<string, object?> {
            ["stage"] = stage, ["clip"] = clip.State.ToString(),
            ["event"] = definition.State.ToString(), ["snapshot"] = snapshot.State.ToString(),
            ["clip_error"] = clip.Error, ["event_error"] = definition.Error,
            ["snapshot_error"] = snapshot.Error,
        });
        ObserveLoad("requested");
        AudioClipAsset source = await clip.Ready;
        ObserveLoad("clip_ready");
        AudioEventAsset audioEvent = await definition.Ready;
        ObserveLoad("event_ready");
        AudioSnapshotAsset snapshotAsset = await snapshot.Ready;
        ObserveLoad("snapshot_ready");
        using var graph = new AudioSourceGraphDefinition()
            .Node(1, AudioSourceGraphNode.Clip(source.Id.ToString(), 1))
            .Output("audio", new AudioGraphPin(1, "audio")).ToAsset();
        AudioBank bank = AudioBanks.Create("managed-grouped-assets");
        bool unloading = false;
        AudioVoice? graphVoice = null;
        background.Pause();
        try {
            bank.Insert("tone", source);
            bank.Insert("event", audioEvent);
            bank.Insert("graph", graph.Asset);
            bank.Insert("snapshot", snapshotAsset);
            Expect.Equal(4u, bank.AssetCount);
            Expect.Equal(AudioBankAssetKind.Clip, bank.AssetKind("tone"));
            Expect.Equal(AudioBankAssetKind.Event, bank.AssetKind("event"));
            Expect.Equal(AudioBankAssetKind.SourceGraph, bank.AssetKind("graph"));
            Expect.Equal(AudioBankAssetKind.Snapshot, bank.AssetKind("snapshot"));
            using var bankClip = bank.Asset<AudioClipAsset>("tone");
            using var bankEvent = bank.Asset<AudioEventAsset>("event");
            using var bankGraph = bank.Asset<AudioSourceGraphAsset>("graph");
            using var bankSnapshot = bank.Asset<AudioSnapshotAsset>("snapshot");
            Expect.Equal(source.Id, bankClip.AssetRef.Id);
            Expect.Equal(audioEvent.Id, bankEvent.AssetRef.Id);
            Expect.Equal(graph.AssetRef.Id, bankGraph.AssetRef.Id);
            Expect.Equal(snapshotAsset.Id, bankSnapshot.AssetRef.Id);
            bool wrongTypeRejected = false;
            try { using var wrong = bank.Asset<AudioClipAsset>("event"); }
            catch (InvalidOperationException) { wrongTypeRejected = true; }
            Expect.True(wrongTypeRejected);
            using var graphMemory = AudioMemory.FromRuntime();
            using var program = bankGraph.Asset.Definition.Prepare(graphMemory, 48_000,
                new AudioSourceGraphOptions { TailSeconds = 0 });
            graphMemory.Dispose();
            clip.Dispose();
            definition.Dispose();
            graph.Dispose();
            snapshot.Dispose();
            using var playing = Audio.CreateEvent(bankEvent.Asset);
            playing.Start();
            Expect.Equal(1u, bank.ResidencyLeases);
            bank.Unload();
            unloading = true;
            Expect.True(bank.Unloading);
            using var rejected = Audio.CreateEvent(bankEvent.Asset);
            bool newStartRejected = false;
            try { rejected.Start(); }
            catch (InvalidOperationException) { newStartRejected = true; }
            Expect.True(newStartRejected);
            await test.Wait.Frames(2);
            Signal(Audio.Render(64));
            Audio.Render(1024);
            await test.Wait.Frames(2);
            Expect.Equal(EventState.Stopped, playing.State);
            Expect.False(AudioBanks.List().Contains(bank));
            Expect.Equal("managed-processor-snapshot", bankSnapshot.Asset.Name);
            graphVoice = Audio.Play(program);
            Signal(Audio.Render(64));
            test.Observe("bank_assets", new Dictionary<string, object?> {
                ["asset_count"] = 4, ["original_identities"] = true,
                ["wrong_type_rejected"] = true, ["automatic_retention"] = true,
                ["new_start_rejected"] = true, ["event_rendered_after_unload"] = true,
                ["final_release_unloaded"] = true, ["graph_rendered_after_unload"] = true,
                ["snapshot_preserved"] = true,
            });
        }
        finally {
            graphVoice?.Stop();
            Audio.Render(256);
            if (!unloading) bank.Unload();
            background.Resume();
        }
    }

    private static void Signal(float[] samples)
    {
        Expect.True(samples.Length > 0);
        foreach (float sample in samples)
            Expect.Near(0.25 * Math.Sqrt(0.5), sample, 0.00001);
    }
}
