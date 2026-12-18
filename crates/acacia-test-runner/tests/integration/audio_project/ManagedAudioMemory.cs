using Acacia.Engine;
using Acacia.Engine.Audio;
using Acacia.Testing;

internal static class ManagedAudioMemory
{
    internal static void Check(TestContext test)
    {
        using var memory = AudioMemory.FromRuntime();
        AudioMemoryUsage before = memory.Usage();
        AudioMemoryUsage samples = memory.Usage(AudioMemoryCategory.Samples);
        AudioBank bank = AudioBanks.Create("managed-memory-budget");
        ulong bankBytes = checked(memory.Usage().ReservedBytes - before.ReservedBytes);
        Expect.IsTrue(bankBytes > 0);
        using var clip = AudioClipAsset.Buffered([0.25f, 0.25f, 0.25f, 0.25f], 48_000, 1);
        try {
            memory.SetLimit(ulong.MaxValue, AudioMemoryCategory.Samples);
            ulong retainedBytes;
            ulong externalBytes;
            using (var probe = AudioClipAsset.Buffered([0.25f, 0.25f, 0.25f, 0.25f], 48_000, 1)) {
                bank.Insert("tone", probe.Asset);
                retainedBytes = checked(memory.Usage().ReservedBytes - before.ReservedBytes);
                Expect.IsTrue(retainedBytes > 16);
                Expect.Equal(samples.ReservedBytes + 16, memory.Usage(AudioMemoryCategory.Samples).ReservedBytes);
                bank.RemoveAsset("tone");
                externalBytes = checked(memory.Usage().ReservedBytes - before.ReservedBytes - bankBytes);
                Expect.IsTrue(externalBytes > 16 && externalBytes < retainedBytes - bankBytes);
                Expect.Equal(samples.ReservedBytes + 16, memory.Usage(AudioMemoryCategory.Samples).ReservedBytes);
            }
            Expect.Equal(before.ReservedBytes + bankBytes, memory.Usage().ReservedBytes);
            memory.SetLimit(checked(before.ReservedBytes + retainedBytes - 1));
            bool refused = false;
            try { bank.Insert("tone", clip.Asset); }
            catch (InvalidOperationException) { refused = true; }
            Expect.IsTrue(refused);
            Expect.Equal(0u, bank.AssetCount);
            Expect.Equal(before.ReservedBytes + bankBytes, memory.Usage().ReservedBytes);
            Expect.Equal(before.RejectedAllocations + 1, memory.Usage().RejectedAllocations);
            memory.SetLimit(checked(before.ReservedBytes + retainedBytes));
            memory.SetLimit(checked(samples.ReservedBytes + 15), AudioMemoryCategory.Samples);
            bool samplesRefused = false;
            try { bank.Insert("tone", clip.Asset); }
            catch (InvalidOperationException) { samplesRefused = true; }
            Expect.IsTrue(samplesRefused);
            Expect.Equal(0u, bank.AssetCount);
            Expect.Equal(before.ReservedBytes + bankBytes, memory.Usage().ReservedBytes);
            memory.SetLimit(checked(samples.ReservedBytes + 16), AudioMemoryCategory.Samples);
            bank.Insert("tone", clip.Asset);
            Expect.Equal(before.ReservedBytes + retainedBytes, memory.Usage().ReservedBytes);
            Expect.Equal(samples.ReservedBytes + 16, memory.Usage(AudioMemoryCategory.Samples).ReservedBytes);
            bool loweringRefused = false;
            try { memory.SetLimit(before.ReservedBytes); }
            catch (InvalidOperationException) { loweringRefused = true; }
            Expect.IsTrue(loweringRefused);
            Expect.Equal(before.ReservedBytes + retainedBytes, memory.Usage().LimitBytes);
            bank.Unload();
            Expect.Equal(before.ReservedBytes + externalBytes, memory.Usage().ReservedBytes);
            clip.Dispose();
            Expect.Equal(before.ReservedBytes, memory.Usage().ReservedBytes);
            test.Observe("memory_budget", new Dictionary<string, object?> {
                ["total_rejected"] = refused,
                ["samples_rejected"] = samplesRefused,
                ["metadata_accounted"] = true,
                ["bank_storage_reclaimed"] = true,
                ["retained_bytes"] = retainedBytes,
                ["category_accounted"] = true,
                ["live_limit_preserved"] = loweringRefused,
                ["external_owner_retained"] = true,
                ["final_release_reclaimed"] = true,
            });
        }
        finally {
            if (AudioBanks.List().Contains(bank)) bank.Unload();
            clip.Dispose();
            memory.SetLimit(before.LimitBytes);
            memory.SetLimit(samples.LimitBytes, AudioMemoryCategory.Samples);
        }
    }

    internal static async Task CheckStreams(TestContext test)
    {
        using var memory = AudioMemory.FromRuntime();
        AudioMemoryUsage before = memory.Usage(AudioMemoryCategory.Streams);
        const ulong initialBytes = 48 * 2 * sizeof(float);
        const ulong replacementBytes = 96 * sizeof(float);
        var options = new AudioPcmStreamOptions { Channels = 1, LatencyMs = 1 };
        AudioPcmStream? stream = null;
        try {
            memory.SetLimit(before.ReservedBytes + initialBytes - 1, AudioMemoryCategory.Streams);
            bool refused = false;
            try { using var rejected = Audio.PlayPcmStream(options); }
            catch (InvalidOperationException) { refused = true; }
            Expect.IsTrue(refused);
            Expect.Equal(before.ReservedBytes, memory.Usage(AudioMemoryCategory.Streams).ReservedBytes);
            memory.SetLimit(before.ReservedBytes + initialBytes, AudioMemoryCategory.Streams);
            stream = Audio.PlayPcmStream(options);
            Expect.Equal(before.ReservedBytes + initialBytes, memory.Usage(AudioMemoryCategory.Streams).ReservedBytes);
            Expect.Equal(4, stream.WriteInterleaved([0.25f, 0.25f, 0.25f, 0.25f]));
            memory.SetLimit(before.ReservedBytes + initialBytes + replacementBytes - 1, AudioMemoryCategory.Streams);
            bool resizeRefused = false;
            try { stream.TryResizeBuffer(96); }
            catch (InvalidOperationException) { resizeRefused = true; }
            Expect.IsTrue(resizeRefused);
            Expect.Equal(48ul, stream.Status.CapacityFrames);
            Expect.Equal(4ul, stream.Status.BufferedFrames);
            Expect.Equal(before.ReservedBytes + initialBytes, memory.Usage(AudioMemoryCategory.Streams).ReservedBytes);
            memory.SetLimit(before.ReservedBytes + initialBytes + replacementBytes, AudioMemoryCategory.Streams);
            Expect.IsTrue(stream.TryResizeBuffer(96));
            Expect.Equal(before.ReservedBytes + initialBytes + replacementBytes, memory.Usage(AudioMemoryCategory.Streams).ReservedBytes);
            stream.Finish();
            Audio.Render(64);
            Expect.IsTrue(memory.Usage(AudioMemoryCategory.Streams).ReservedBytes > before.ReservedBytes);
            stream.Dispose();
            stream = null;
            Audio.Render(64);
            await test.Wait.Frames(2);
            Expect.Equal(before.ReservedBytes, memory.Usage(AudioMemoryCategory.Streams).ReservedBytes);
            test.Observe("stream_memory_budget", new Dictionary<string, object?> {
                ["start_rejected"] = refused, ["resize_rejected"] = resizeRefused,
                ["queued_pcm_preserved"] = true, ["overlap_charged"] = true,
                ["final_release_reclaimed"] = true,
            });
        }
        finally {
            stream?.Dispose();
            Audio.Render(64);
            memory.SetLimit(before.LimitBytes, AudioMemoryCategory.Streams);
        }
    }

    internal static async Task CheckSubscriptions(TestContext test, AudioVoice background)
    {
        using var memory = AudioMemory.FromRuntime();
        var before = memory.Usage(AudioMemoryCategory.Analysis);
        var options = new AudioPcmOptions { CapacityFrames = 16 };
        foreach (bool voice in new[] { false, true }) {
            AudioPcmSubscription? subscription = null;
            AudioPcmSubscription Create() => voice
                ? background.SubscribePcm(options)
                : AudioMixer.SubscribePcm(AudioBusId.Master, options);
            try {
                memory.SetLimit(before.ReservedBytes, AudioMemoryCategory.Analysis);
                bool refused = false;
                try { using var rejected = Create(); }
                catch (InvalidOperationException) { refused = true; }
                Expect.IsTrue(refused);
                Expect.Equal(before.ReservedBytes, memory.Usage(AudioMemoryCategory.Analysis).ReservedBytes);
                memory.SetLimit(before.LimitBytes, AudioMemoryCategory.Analysis);
                subscription = Create();
                Expect.IsTrue(memory.Usage(AudioMemoryCategory.Analysis).ReservedBytes > before.ReservedBytes);
                Audio.Render(8);
                Expect.Equal(8ul, subscription.Status.AvailableFrames);
                subscription.Stop();
                await test.Wait.Frames(2);
                Audio.Render(8);
                Expect.IsTrue(memory.Usage(AudioMemoryCategory.Analysis).ReservedBytes > before.ReservedBytes);
                float[] samples = new float[16];
                Expect.Equal(8, subscription.Read(samples).Frames);
                Expect.IsTrue(samples.Any(sample => sample != 0));
                subscription.Dispose();
                subscription = null;
                await test.Wait.Frames(2);
                Audio.Render(8);
                Expect.Equal(before.ReservedBytes, memory.Usage(AudioMemoryCategory.Analysis).ReservedBytes);
            }
            finally {
                subscription?.Dispose();
                memory.SetLimit(before.LimitBytes, AudioMemoryCategory.Analysis);
            }
        }
        test.Observe("pcm_subscription_memory_budget", new Dictionary<string, object?> {
            ["bus_admission_rejected"] = true, ["voice_admission_rejected"] = true,
            ["stopped_reader_retains_storage"] = true, ["queued_pcm_preserved"] = true,
            ["final_release_reclaimed"] = true,
        });
    }

    internal static async Task CheckOffline(TestContext test)
    {
        using var memory = AudioMemory.FromRuntime();
        using var observer = AudioMemory.FromRuntime();
        var before = memory.Usage();
        var analysisBefore = memory.Usage(AudioMemoryCategory.Analysis);
        using var clip = AudioClipAsset.Buffered([0.25f, -0.25f], 48_000, 1);
        AudioClipAnalysis? job = null;
        try {
            memory.SetLimit(analysisBefore.ReservedBytes, AudioMemoryCategory.Analysis);
            bool refused = false;
            try { using var rejected = AudioClipAnalysis.Create(clip.Asset, memory); }
            catch (InvalidOperationException) { refused = true; }
            Expect.IsTrue(refused);
            Expect.Equal(before.ReservedBytes, memory.Usage().ReservedBytes);
            memory.SetLimit(analysisBefore.LimitBytes, AudioMemoryCategory.Analysis);
            var preparing = Task.Run(() => AudioClipAnalysis.Create(clip.Asset, memory));
            while (!preparing.IsCompleted) await test.Wait.Frames(1);
            var prepared = preparing.GetAwaiter().GetResult();
            job = prepared;
            Expect.IsTrue(observer.Usage(AudioMemoryCategory.Analysis).ReservedBytes > analysisBefore.ReservedBytes);
            clip.Dispose();
            memory.Dispose();
            var processing = Task.Run(() => prepared.Step(2));
            while (!processing.IsCompleted) await test.Wait.Frames(1);
            var progress = processing.GetAwaiter().GetResult();
            Expect.Equal(AudioClipAnalysisState.Finished, progress.State);
            Expect.Equal(0.25f, progress.Rms);
            job.Dispose();
            job = null;
            Expect.Equal(before.ReservedBytes, observer.Usage().ReservedBytes);
            test.Observe("offline_memory_budget", new Dictionary<string, object?> {
                ["admission_rejected"] = refused,
                ["worker_uses_runtime_budget"] = true,
                ["released_handles_keep_job_valid"] = true,
                ["final_release_reclaimed"] = true,
            });
        }
        finally {
            job?.Dispose();
            observer.SetLimit(analysisBefore.LimitBytes, AudioMemoryCategory.Analysis);
        }
    }
}
