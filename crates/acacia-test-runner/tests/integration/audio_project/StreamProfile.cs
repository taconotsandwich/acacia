using Acacia.Engine;
using Acacia.Testing;

internal static class StreamProfile
{
    internal static void Check(TestContext test, string path)
    {
        AudioBank bank = AudioBanks.Create("stream-profile-acceptance");
        try {
            var options = new AudioBankLoadOptions(AudioCodec.Wav, AudioClipLoadType.Streaming, 0);
            bank.LoadClip("file", path, options);
            AudioDiagnostics beforeFile = Audio.Diagnostics;
            Drain(bank, "file");
            AudioDiagnostics file = Audio.Diagnostics;
            Expect.True(file.StreamIoCalls > beforeFile.StreamIoCalls);
            Expect.True(file.StreamIoBytes > beforeFile.StreamIoBytes);
            Expect.True(file.StreamMaxMicros >= file.StreamIoMaxMicros);
            Expect.True(file.StreamMaxMicros >= file.StreamProcessingMaxMicros);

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
            });
        }
        finally {
            bank.Unload();
        }
    }

    private static void Drain(AudioBank bank, string name)
    {
        using AssetHandle<AudioClipAsset> clip = bank.Clip(name);
        AudioVoice voice = Audio.Play(clip.Asset, new AudioPlayOptions { Volume = 0 });
        using AudioVoiceMonitor monitor = voice.GetMonitor();
        try {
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
