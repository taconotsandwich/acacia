using Acacia.Engine;
using Acacia.Engine.Audio;
using Acacia.Testing;

internal static class ManagedCaptureMemory
{
    internal static async Task Check(TestContext test)
    {
        using var memory = AudioMemory.FromRuntime();
        AudioMemoryUsage before = memory.Usage(AudioMemoryCategory.Recording);
        string directory = Path.Combine(Path.GetTempPath(), "acacia-capture-budget-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(directory);
        string path = Path.Combine(directory, "capture.wav");
        var options = new AudioCaptureOptions { Format = AudioCaptureFormat.Float32, BufferMs = 1 };
        bool capturing = false;
        try {
            File.WriteAllText(path, "preserve this file");
            memory.SetLimit(before.ReservedBytes, AudioMemoryCategory.Recording);
            bool refused = false;
            try { AudioMixer.StartCapture(AudioBusId.Master, path, options); capturing = true; }
            catch (InvalidOperationException) { refused = true; }
            Expect.IsTrue(refused);
            Expect.Equal("preserve this file", File.ReadAllText(path));
            Expect.Equal(before.ReservedBytes, memory.Usage(AudioMemoryCategory.Recording).ReservedBytes);
            memory.SetLimit(before.LimitBytes, AudioMemoryCategory.Recording);
            AudioMixer.StartCapture(AudioBusId.Master, path, options);
            capturing = true;
            ulong admitted = memory.Usage(AudioMemoryCategory.Recording).ReservedBytes;
            Expect.IsTrue(admitted > before.ReservedBytes);
            float[] expected = Audio.Render(8);
            AudioCaptureStatus status = AudioMixer.StopCapture(AudioBusId.Master)
                ?? throw new InvalidOperationException("Capture disappeared");
            capturing = false;
            Expect.Equal(8ul, status.Frames);
            Expect.IsTrue(status.Finished && status.Error is null);
            Expect.SequenceEqual(expected, WaveSamples.ReadFloatStereo(path, 48_000));
            ulong retained = memory.Usage(AudioMemoryCategory.Recording).ReservedBytes;
            Expect.IsTrue(retained > before.ReservedBytes && retained < admitted);
            await test.Wait.Frames(2);
            Audio.Render(8);
            await test.Wait.Frames(2);
            Expect.Equal(before.ReservedBytes, memory.Usage(AudioMemoryCategory.Recording).ReservedBytes);
            test.Observe("capture_memory_budget", new Dictionary<string, object?> {
                ["admission_preserves_file"] = refused,
                ["writer_release_while_tap_retained"] = true,
                ["recorded_frames_preserved"] = true,
                ["final_release_reclaimed"] = true,
            });
        }
        finally {
            if (capturing) AudioMixer.StopCapture(AudioBusId.Master);
            memory.SetLimit(before.LimitBytes, AudioMemoryCategory.Recording);
            Directory.Delete(directory, true);
        }
    }
}
