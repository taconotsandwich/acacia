using Acacia.Engine;
using Acacia.Testing;

internal static class ManagedAudioMemory
{
    internal static void Check(TestContext test)
    {
        AudioMemoryUsage before = AudioMemory.Usage();
        AudioMemoryUsage samples = AudioMemory.Usage(AudioMemoryCategory.Samples);
        AudioBank bank = AudioBanks.Create("managed-memory-budget");
        using var clip = AudioClipAsset.Buffered([0.25f, 0.25f, 0.25f, 0.25f], 48_000, 1);
        try {
            AudioMemory.SetLimit(ulong.MaxValue, AudioMemoryCategory.Samples);
            AudioMemory.SetLimit(checked(before.ReservedBytes + 15));
            bool refused = false;
            try { bank.Insert("tone", clip.Asset); }
            catch (InvalidOperationException) { refused = true; }
            Expect.True(refused);
            Expect.Equal(0u, bank.AssetCount);
            Expect.Equal(before.ReservedBytes, AudioMemory.Usage().ReservedBytes);
            Expect.Equal(before.RejectedAllocations + 1, AudioMemory.Usage().RejectedAllocations);
            AudioMemory.SetLimit(checked(before.ReservedBytes + 16));
            bank.Insert("tone", clip.Asset);
            Expect.Equal(before.ReservedBytes + 16, AudioMemory.Usage().ReservedBytes);
            Expect.Equal(samples.ReservedBytes + 16, AudioMemory.Usage(AudioMemoryCategory.Samples).ReservedBytes);
            bool loweringRefused = false;
            try { AudioMemory.SetLimit(before.ReservedBytes); }
            catch (InvalidOperationException) { loweringRefused = true; }
            Expect.True(loweringRefused);
            Expect.Equal(before.ReservedBytes + 16, AudioMemory.Usage().LimitBytes);
            bank.Unload();
            Expect.Equal(before.ReservedBytes + 16, AudioMemory.Usage().ReservedBytes);
            clip.Dispose();
            Expect.Equal(before.ReservedBytes, AudioMemory.Usage().ReservedBytes);
            test.Observe("memory_budget", new Dictionary<string, object?> {
                ["total_rejected"] = refused,
                ["category_accounted"] = true,
                ["live_limit_preserved"] = loweringRefused,
                ["external_owner_retained"] = true,
                ["final_release_reclaimed"] = true,
            });
        }
        finally {
            if (AudioBanks.List().Contains(bank)) bank.Unload();
            clip.Dispose();
            AudioMemory.SetLimit(before.LimitBytes);
            AudioMemory.SetLimit(samples.LimitBytes, AudioMemoryCategory.Samples);
        }
    }

    internal static async Task CheckStreams(TestContext test)
    {
        AudioMemoryUsage before = AudioMemory.Usage(AudioMemoryCategory.Streams);
        const ulong initialBytes = 48 * 2 * sizeof(float);
        const ulong replacementBytes = 96 * sizeof(float);
        var options = new AudioPcmStreamOptions { Channels = 1, LatencyMs = 1 };
        AudioPcmStream? stream = null;
        try {
            AudioMemory.SetLimit(before.ReservedBytes + initialBytes - 1, AudioMemoryCategory.Streams);
            bool refused = false;
            try { using var rejected = Audio.PlayPcmStream(options); }
            catch (InvalidOperationException) { refused = true; }
            Expect.True(refused);
            Expect.Equal(before.ReservedBytes, AudioMemory.Usage(AudioMemoryCategory.Streams).ReservedBytes);
            AudioMemory.SetLimit(before.ReservedBytes + initialBytes, AudioMemoryCategory.Streams);
            stream = Audio.PlayPcmStream(options);
            Expect.Equal(before.ReservedBytes + initialBytes, AudioMemory.Usage(AudioMemoryCategory.Streams).ReservedBytes);
            Expect.Equal(4, stream.WriteInterleaved([0.25f, 0.25f, 0.25f, 0.25f]));
            AudioMemory.SetLimit(before.ReservedBytes + initialBytes + replacementBytes - 1, AudioMemoryCategory.Streams);
            bool resizeRefused = false;
            try { stream.TryResizeBuffer(96); }
            catch (InvalidOperationException) { resizeRefused = true; }
            Expect.True(resizeRefused);
            Expect.Equal(48ul, stream.Status.CapacityFrames);
            Expect.Equal(4ul, stream.Status.BufferedFrames);
            Expect.Equal(before.ReservedBytes + initialBytes, AudioMemory.Usage(AudioMemoryCategory.Streams).ReservedBytes);
            AudioMemory.SetLimit(before.ReservedBytes + initialBytes + replacementBytes, AudioMemoryCategory.Streams);
            Expect.True(stream.TryResizeBuffer(96));
            Expect.Equal(before.ReservedBytes + initialBytes + replacementBytes, AudioMemory.Usage(AudioMemoryCategory.Streams).ReservedBytes);
            stream.Finish();
            Audio.Render(64);
            Expect.True(AudioMemory.Usage(AudioMemoryCategory.Streams).ReservedBytes > before.ReservedBytes);
            stream.Dispose();
            stream = null;
            Audio.Render(64);
            await test.Wait.Frames(2);
            Expect.Equal(before.ReservedBytes, AudioMemory.Usage(AudioMemoryCategory.Streams).ReservedBytes);
            test.Observe("stream_memory_budget", new Dictionary<string, object?> {
                ["start_rejected"] = refused, ["resize_rejected"] = resizeRefused,
                ["queued_pcm_preserved"] = true, ["overlap_charged"] = true,
                ["final_release_reclaimed"] = true,
            });
        }
        finally {
            stream?.Dispose();
            Audio.Render(64);
            AudioMemory.SetLimit(before.LimitBytes, AudioMemoryCategory.Streams);
        }
    }
}
