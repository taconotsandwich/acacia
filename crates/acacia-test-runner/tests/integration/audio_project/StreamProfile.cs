using Acacia.Engine;
using Acacia.Engine.Audio;
using Acacia.Testing;

internal static class StreamProfile
{
    internal static void Check(TestContext test, string path)
    {
        AudioBank bank = AudioBanks.Create("stream-profile-acceptance");
        AudioStreamBufferOptions originalBuffers = Audio.StreamBuffers;
        try {
            AudioMixerSettingsAsset settings = ProjectSettings.Get<AudioMixerSettingsAsset>();
            Expect.Equal(settings.StreamRefillPercent, (int)originalBuffers.RefillPercent);
            Expect.Equal(settings.StreamReadChunkBytes, (int)originalBuffers.ReadChunkBytes);
            Expect.Equal(settings.StreamPrebufferPercent, (int)originalBuffers.PrebufferPercent);
            var buffers = new AudioStreamBufferOptions {
                RingMs = 1, DecodeFrames = 128, ReadChunkBytes = 512, RefillPercent = 73, PrebufferPercent = 51,
            };
            Audio.StreamBuffers = buffers;
            Expect.Equal(buffers, Audio.StreamBuffers);
            var options = new AudioBankLoadOptions(AudioCodec.Wav, AudioClipLoadType.Streaming, 0);
            bank.LoadClip("file", path, options);
            AudioDiagnostics beforeFile = Audio.Diagnostics;
            Drain(bank, "file");
            AudioDiagnostics file = Audio.Diagnostics;
            Expect.IsTrue(file.StreamIoCalls > beforeFile.StreamIoCalls);
            Expect.IsTrue(file.StreamIoBytes > beforeFile.StreamIoBytes);
            Expect.IsTrue(file.StreamMaxMicros >= file.StreamIoMaxMicros);
            Expect.IsTrue(file.StreamMaxMicros >= file.StreamProcessingMaxMicros);

            bank.LoadClip("memory", File.ReadAllBytes(path), options);
            AudioDiagnostics beforeMemory = Audio.Diagnostics;
            Drain(bank, "memory");
            AudioDiagnostics memory = Audio.Diagnostics;
            Expect.Equal(beforeMemory.StreamIoCalls, memory.StreamIoCalls);
            Expect.Equal(beforeMemory.StreamIoBytes, memory.StreamIoBytes);
            test.Observe("stream_profile", new Dictionary<string, object?> {
                ["file_calls"] = file.StreamIoCalls - beforeFile.StreamIoCalls,
                ["file_bytes"] = file.StreamIoBytes - beforeFile.StreamIoBytes,
                ["memory_calls"] = memory.StreamIoCalls - beforeMemory.StreamIoCalls,
                ["memory_bytes"] = memory.StreamIoBytes - beforeMemory.StreamIoBytes,
                ["stream_max_micros"] = file.StreamMaxMicros,
                ["processing_max_micros"] = file.StreamProcessingMaxMicros,
                ["io_max_micros"] = file.StreamIoMaxMicros,
                ["cost_resets_verified"] = true,
                ["refill_percent"] = buffers.RefillPercent,
                ["prebuffer_percent"] = buffers.PrebufferPercent,
                ["ring_ms"] = buffers.RingMs,
                ["read_chunk_bytes"] = buffers.ReadChunkBytes,
                ["live_buffer_changes_verified"] = true,
                ["budget_rejection_preserves_policy"] = true,
            });
        }
        finally {
            Audio.StreamBuffers = originalBuffers;
            bank.Unload();
        }
    }

    private static void CheckCostResets(AudioVoice voice)
    {
        AudioEffect effect = voice.AddEffect(AudioEffectKind.Gain);
        AudioBus bus = AudioMixer.MasterBus;
        double start = Audio.DspTime;
        Expect.SequenceEqual(new float[] { 0.125f, -0.25f }, Audio.Render(1));
        AudioCpuCost beforeEffect = effect.Cost;
        Expect.IsTrue(beforeEffect.Measurements > 0);
        effect.ResetCost();
        Expect.Equal(new AudioCpuCost(0, 0, beforeEffect.Window + 1, 0), effect.Cost);
        Expect.SequenceEqual(new float[] { 0.125f, -0.25f }, Audio.Render(1));
        Expect.Equal(1ul, effect.Cost.Measurements);
        AudioBusCpuCost beforeBus = bus.Cost;
        bus.ResetCost();
        Expect.Equal(new AudioCpuCost(0, 0, beforeBus.Exclusive.Window + 1, 0), bus.Cost.Exclusive);
        Expect.Equal(new AudioCpuCost(0, 0, beforeBus.Inclusive.Window + 1, 0), bus.Cost.Inclusive);
        AudioDiagnostics before = Audio.Diagnostics;
        beforeEffect = effect.Cost;
        Audio.ResetCosts();
        AudioDiagnostics reset = Audio.Diagnostics;
        Expect.Equal(before.RenderWindow + 1, reset.RenderWindow);
        Expect.Equal(before.StreamWindow + 1, reset.StreamWindow);
        Expect.Equal(0ul, reset.RenderMeasurements);
        Expect.Equal(0ul, reset.StreamMeasurements);
        Expect.Equal(before.StreamIoCalls, reset.StreamIoCalls);
        Expect.Equal(before.StreamIoBytes, reset.StreamIoBytes);
        Expect.Equal(before.CommandsDropped, reset.CommandsDropped);
        Expect.Equal(new AudioCpuCost(0, 0, beforeEffect.Window + 1, 0), effect.Cost);
        Expect.Equal(beforeBus.Exclusive.Window + 1, bus.Cost.Exclusive.Window);
        AudioMixer.ResetCosts();
        Expect.Equal(beforeBus.Exclusive.Window + 2, bus.Cost.Exclusive.Window);
        Expect.Equal(0ul, bus.Cost.Exclusive.Measurements);
        Expect.Equal(0f, effect.GetParameter(AudioGainParam.GainDb));
        Expect.Equal(0ul, effect.LatencyFrames);
        Expect.SequenceEqual(new float[] { 0.125f, -0.25f }, Audio.Render(1));
        Expect.Equal(1ul, effect.Cost.Measurements);
        Expect.Equal(1ul, Audio.Diagnostics.RenderMeasurements);
        Expect.Near(start + 3.0 / 48_000, Audio.DspTime, 1e-12);
    }

    private static void CheckLiveBuffers()
    {
        AudioStreamBufferOptions original = Audio.StreamBuffers;
        using var memory = AudioMemory.FromRuntime();
        AudioMemoryUsage before = memory.Usage(AudioMemoryCategory.Streams);
        try {
            AudioStreamBufferStatus retained = Audio.StreamBufferStatus;
            memory.SetLimit(before.ReservedBytes, AudioMemoryCategory.Streams);
            bool rejected = false;
            try { Audio.StreamBuffers = original with { DecodeFrames = original.DecodeFrames + 128 }; }
            catch (InvalidOperationException) { rejected = true; }
            Expect.IsTrue(rejected);
            Expect.Equal(original, Audio.StreamBuffers);
            Expect.Equal(retained.CapacityFrames, Audio.StreamBufferStatus.CapacityFrames);
            Expect.Equal(retained.RequestedCapacityFrames, Audio.StreamBufferStatus.RequestedCapacityFrames);
            Expect.Equal(before.ReservedBytes, memory.Usage(AudioMemoryCategory.Streams).ReservedBytes);
            memory.SetLimit(before.LimitBytes, AudioMemoryCategory.Streams);
            Audio.StreamBuffers = original with { RingMs = 4, DecodeFrames = 256, ReadChunkBytes = 256 };
            AudioStreamBufferStatus grown = Audio.StreamBufferStatus;
            Expect.IsTrue(grown.ActiveDecoders > 0);
            Expect.Equal(grown.CapacityFrames, grown.RequestedCapacityFrames);
            Expect.IsTrue(grown.CapacityFrames >= 192);
            Audio.Render(1);
            Audio.StreamBuffers = original;
            for (int block = 0; block < 256 && Audio.StreamBufferStatus.PendingDecoders > 0; block++)
                Audio.Render(16);
            AudioStreamBufferStatus applied = Audio.StreamBufferStatus;
            Expect.Equal(0u, applied.PendingDecoders);
            Expect.Equal(applied.CapacityFrames, applied.RequestedCapacityFrames);
            Expect.IsTrue(applied.DecodedFrames >= grown.DecodedFrames);
            Expect.IsTrue(applied.RefillCount >= grown.RefillCount);
        }
        finally {
            memory.SetLimit(before.LimitBytes, AudioMemoryCategory.Streams);
            Audio.StreamBuffers = original;
        }
    }

    private static void Drain(AudioBank bank, string name)
    {
        using AssetHandle<AudioClipAsset> clip = bank.Asset<AudioClipAsset>(name);
        AudioVoice voice = Audio.Play(clip.Asset, new AudioPlayOptions { Volume = 0 });
        using AudioVoiceMonitor monitor = voice.GetMonitor();
        try {
            CheckCostResets(voice);
            CheckLiveBuffers();
            for (int block = 0; block < 128 && !monitor.Read().IsTerminal; block++)
                Audio.Render(1024);
            Expect.Equal(AudioRenderState.Finished, monitor.Read().State);
        }
        finally {
            if (!monitor.Read().IsTerminal) {
                voice.Stop();
                Audio.Render(1024);
            }
        }
    }
}
