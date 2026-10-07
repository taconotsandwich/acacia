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
}
