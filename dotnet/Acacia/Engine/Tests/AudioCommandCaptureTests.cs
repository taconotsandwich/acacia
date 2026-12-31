using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using Acacia.Engine.Audio;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class AudioCommandCaptureTests
{
    private static (AudioCommandCaptureLog Log, float[] Samples) Fixture()
    {
        using var fixture = JsonDocument.Parse(
            File.ReadAllBytes(Path.Combine(AppContext.BaseDirectory, "Fixtures", "audio-command-replay.json"))
        );
        var log = AudioCommandCaptureLog.FromJson(
            Encoding.UTF8.GetBytes(fixture.RootElement.GetProperty("log").GetRawText())
        );
        var samples = fixture
            .RootElement.GetProperty("samples")
            .EnumerateArray()
            .Select(value => value.GetSingle())
            .ToArray();
        return (log, samples);
    }

    [Fact]
    public async Task SavedRustCaptureReplaysOnWorkerWithIndependentStorageAndCallerChunkSizes()
    {
        using var memory = AudioMemory.Create();
        if (System.Environment.GetEnvironmentVariable("ACACIA_COMMAND_REPLAY_REQUIRE_NO_REFLECTION") == "1")
            Assert.False(JsonSerializer.IsReflectionEnabledByDefault);
        var (log, expected) = Fixture();
        Assert.Equal(ulong.MaxValue - 1024, log.StartDspSample);
        Assert.Equal(48000u, log.SampleRate);
        Assert.Equal(AudioCheckpointStatus.Ready, log.Status.Checkpoint);
        Assert.False(log.Status.Recording);
        Assert.Equal(2ul, log.Status.AcceptedCommands);
        Assert.Equal(2ul, log.Status.Dispatched);
        Assert.Equal(2, log.Commands.GetArrayLength());
        Assert.Equal(
            log.StartDspSample,
            log.Commands[0].GetProperty("application").GetProperty("dsp_sample").GetUInt64()
        );
        Assert.Equal(2, log.RenderBlocks.GetArrayLength());
        Assert.Equal(JsonValueKind.Object, log.Checkpoint.ValueKind);
        Assert.Equal(JsonValueKind.Object, log.Config.ValueKind);
        Assert.Equal(0, log.GraphInputs.GetArrayLength());
        Assert.Equal(0, log.AnalyzerObservations.GetArrayLength());
        Assert.Equal(0, log.StreamObservations.GetArrayLength());
        byte[] saved = log.ToJson();
        var restored = AudioCommandCaptureLog.FromJson(saved);
        saved[0] = 0;
        Assert.Equal(log.ToJson(), restored.ToJson());
        memory.SetLimit(0, AudioMemoryCategory.Recording);
        AudioExceptionTests.Refused(AudioError.MemoryBudget, () => AudioCommandReplay.Create(restored, memory));
        Assert.Equal(0ul, memory.Usage().ReservedBytes);
        memory.SetLimit(ulong.MaxValue, AudioMemoryCategory.Recording);
        memory.SetLimit(0, AudioMemoryCategory.Streams);
        AudioExceptionTests.Refused(AudioError.MemoryBudget, () => AudioCommandReplay.Create(restored, memory));
        Assert.Equal(0ul, memory.Usage().ReservedBytes);
        memory.SetLimit(ulong.MaxValue, AudioMemoryCategory.Streams);
        memory.SetLimit(0, AudioMemoryCategory.Dsp);
        AudioExceptionTests.Refused(AudioError.MemoryBudget, () => AudioCommandReplay.Create(restored, memory));
        Assert.Equal(0ul, memory.Usage().ReservedBytes);
        memory.SetLimit(ulong.MaxValue, AudioMemoryCategory.Dsp);
        memory.SetLimit(0, AudioMemoryCategory.Samples);
        AudioExceptionTests.Refused(AudioError.MemoryBudget, () => AudioCommandReplay.Create(restored, memory));
        Assert.Equal(0ul, memory.Usage().ReservedBytes);
        memory.SetLimit(ulong.MaxValue, AudioMemoryCategory.Samples);
        using var replay = AudioCommandReplay.Create(restored, memory);
        Assert.True(memory.Usage(AudioMemoryCategory.Samples).ReservedBytes > 0);
        Assert.True(memory.Usage(AudioMemoryCategory.Dsp).ReservedBytes > 0);
        Assert.True(memory.Usage(AudioMemoryCategory.Streams).ReservedBytes > 0);
        Assert.Equal(48000u, replay.SampleRate);
        Assert.Equal(2, replay.Channels);
        Assert.Equal(12ul, replay.TotalFrames);
        Assert.Equal(0ul, replay.PositionFrames);
        Assert.False(replay.IsFinished);
        float[] invalid = [7, 7, 7];
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () => replay.Render(invalid));
        Assert.Equal(new float[] { 7, 7, 7 }, invalid);
        Assert.Equal(0ul, replay.PositionFrames);
        var samples = await Task.Run(() =>
        {
            List<float> samples = [];
            float[] buffer = new float[10];
            while (!replay.IsFinished)
            {
                Array.Fill(buffer, 99);
                int frames = replay.Render(buffer);
                samples.AddRange(buffer.AsSpan(0, frames * 2).ToArray());
                Assert.All(buffer.Skip(frames * 2), value => Assert.Equal(0, value));
            }
            return samples.ToArray();
        });
        Assert.Equal(expected, samples);
        Assert.Contains(samples, sample => sample != 0);
        Assert.Equal(12ul, replay.Progress.PositionFrames);
        Assert.Equal(0, replay.Render(new float[4]));
        replay.Dispose();
        Assert.Equal(0ul, memory.Usage().ReservedBytes);
        Assert.Throws<ObjectDisposedException>(() => replay.Progress);
        Assert.Throws<ObjectDisposedException>(() => replay.Render(new float[2]));
        using var again = AudioCommandReplay.Create(log, memory);
        float[] whole = new float[expected.Length];
        Assert.Equal(12, again.Render(whole));
        Assert.Equal(expected, whole);
        using var retainedMemory = AudioMemory.Create();
        using var retained = AudioCommandReplay.Create(log, retainedMemory);
        retainedMemory.Dispose();
        Assert.Equal(12, retained.Render(whole));
        Assert.Equal(expected, whole);
    }

    [Fact]
    public void IncompleteAndMalformedCapturesFailWithoutCreatingReplay()
    {
        using var memory = AudioMemory.Create();
        Assert.Throws<InvalidOperationException>(() => Audio.Audio.CaptureCommands());
        Assert.ThrowsAny<JsonException>(() => AudioCommandCaptureLog.FromJson("not json"u8));
        Assert.Throws<KeyNotFoundException>(() => AudioCommandCaptureLog.FromJson("{}"u8));
        Assert.Throws<ArgumentNullException>(() => AudioCommandReplay.Create(null!, memory));
        var (log, _) = Fixture();
        Assert.Throws<ArgumentNullException>(() => AudioCommandReplay.Create(log, null!));
        using var released = AudioMemory.Create();
        released.Dispose();
        Assert.Throws<ObjectDisposedException>(() => AudioCommandReplay.Create(log, released));
        JsonNode incomplete = JsonNode.Parse(log.ToJson())!;
        incomplete["status"]!["recording"] = true;
        var active = AudioCommandCaptureLog.FromJson(Encoding.UTF8.GetBytes(incomplete.ToJsonString()));
        Assert.True(active.Status.Recording);
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () => AudioCommandReplay.Create(active, memory));
        incomplete["status"]!["recording"] = false;
        incomplete["status"]!["missed_commands"] = 1;
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            AudioCommandReplay.Create(
                AudioCommandCaptureLog.FromJson(Encoding.UTF8.GetBytes(incomplete.ToJsonString())),
                memory
            )
        );
        incomplete["status"]!["missed_commands"] = 0;
        incomplete["checkpoint"] = null;
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            AudioCommandReplay.Create(
                AudioCommandCaptureLog.FromJson(Encoding.UTF8.GetBytes(incomplete.ToJsonString())),
                memory
            )
        );
    }
}
