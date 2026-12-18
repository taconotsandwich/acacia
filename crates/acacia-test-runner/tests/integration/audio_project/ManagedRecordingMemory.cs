using Acacia.Engine;
using Acacia.Engine.Audio;
using Acacia.Testing;

internal static class ManagedRecordingMemory
{
    internal static async Task Check(TestContext test, AudioVoice background)
    {
        using var memory = AudioMemory.FromRuntime();
        var options = new AudioRecordingOptions { MaxFrames = 16 };
        foreach (bool voice in new[] { false, true }) {
            AudioMemoryUsage before = memory.Usage();
            AudioMemoryUsage buffers = memory.Usage(AudioMemoryCategory.Recording);
            AudioMemoryUsage samples = memory.Usage(AudioMemoryCategory.Samples);
            AudioRecording? recording = null;
            AssetHandle<AudioClipAsset>? clip = null;
            AudioRecording Create() => voice
                ? background.StartRecording(options)
                : AudioMixer.StartRecording(AudioBusId.Master, options);
            try {
                foreach (AudioMemoryCategory category in new[] { AudioMemoryCategory.Recording, AudioMemoryCategory.Samples }) {
                    AudioMemoryUsage categoryBefore = memory.Usage(category);
                    memory.SetLimit(categoryBefore.ReservedBytes, category);
                    bool refused = false;
                    try { using var rejected = Create(); }
                    catch (InvalidOperationException) { refused = true; }
                    Expect.IsTrue(refused);
                    Expect.Equal(before.ReservedBytes, memory.Usage().ReservedBytes);
                    memory.SetLimit(categoryBefore.LimitBytes, category);
                }
                recording = Create();
                ulong admittedBuffers = memory.Usage(AudioMemoryCategory.Recording).ReservedBytes;
                Expect.IsTrue(admittedBuffers > buffers.ReservedBytes);
                Expect.Equal(samples.ReservedBytes + 16ul * 2 * 2 * sizeof(float),
                    memory.Usage(AudioMemoryCategory.Samples).ReservedBytes);
                memory.SetLimit(memory.Usage().ReservedBytes);
                memory.SetLimit(memory.Usage(AudioMemoryCategory.Samples).ReservedBytes, AudioMemoryCategory.Samples);
                Audio.Render(8);
                AudioRecordedClip take = recording.Finish();
                recording = null;
                clip = take.Clip;
                Expect.Equal(8ul, take.Status.Frames);
                Expect.Equal(64ul, clip.Asset.SampleBytes);
                Expect.Equal(samples.ReservedBytes + 64, memory.Usage(AudioMemoryCategory.Samples).ReservedBytes);
                Expect.Equal(admittedBuffers, memory.Usage(AudioMemoryCategory.Recording).ReservedBytes);
                memory.SetLimit(before.LimitBytes);
                memory.SetLimit(samples.LimitBytes, AudioMemoryCategory.Samples);
                await test.Wait.Frames(2);
                Audio.Render(8);
                await test.Wait.Frames(2);
                Expect.Equal(buffers.ReservedBytes, memory.Usage(AudioMemoryCategory.Recording).ReservedBytes);
                Expect.Equal(samples.ReservedBytes + 64, memory.Usage(AudioMemoryCategory.Samples).ReservedBytes);
                clip.Dispose();
                clip = null;
                await test.Wait.Frames(2);
                Expect.Equal(before.ReservedBytes, memory.Usage().ReservedBytes);
            }
            finally {
                recording?.Dispose();
                clip?.Dispose();
                memory.SetLimit(before.LimitBytes);
                memory.SetLimit(buffers.LimitBytes, AudioMemoryCategory.Recording);
                memory.SetLimit(samples.LimitBytes, AudioMemoryCategory.Samples);
            }
        }
        test.Observe("recording_memory_budget", new Dictionary<string, object?> {
            ["bus_admission_rejected"] = true, ["voice_admission_rejected"] = true,
            ["export_admission_rollback"] = true, ["finish_at_limit"] = true,
            ["clip_outlives_recording_buffers"] = true, ["final_release_reclaimed"] = true,
        });
    }
}
