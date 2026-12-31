using System.Text;
using System.Text.Json;
using Acacia.Engine.Audio;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class AudioCommandReplayResultsTests
{
    private static (AudioCommandCaptureLog Log, JsonElement Expected) Fixture(string name)
    {
        if (System.Environment.GetEnvironmentVariable("ACACIA_COMMAND_REPLAY_REQUIRE_NO_REFLECTION") == "1")
            Assert.False(JsonSerializer.IsReflectionEnabledByDefault);
        using var document = JsonDocument.Parse(
            File.ReadAllBytes(Path.Combine(AppContext.BaseDirectory, "Fixtures", $"audio-command-{name}.json"))
        );
        var root = document.RootElement.Clone();
        return (AudioCommandCaptureLog.FromJson(Encoding.UTF8.GetBytes(root.GetProperty("log").GetRawText())), root);
    }

    private static float[] Samples(JsonElement root, string name) =>
        root.GetProperty(name).EnumerateArray().Select(value => value.GetSingle()).ToArray();

    private static void AssertSpectrum(float[] expected, float[] expectedPhases, float[] actual, float[] actualPhases)
    {
        Assert.Equal(expected.Length, actual.Length);
        Assert.Equal(expected.Length, expectedPhases.Length);
        Assert.Equal(expected.Length, actualPhases.Length);
        // FFT rounding can rotate a near-zero bin freely. Compare its complex
        // value at the same amplitude tolerance, including across -PI/PI.
        for (int i = 0; i < expected.Length; i++)
        {
            Assert.InRange(MathF.Abs(expected[i] - actual[i]), 0, 0.000001f);
            Assert.InRange(
                MathF.Abs(expected[i] * MathF.Cos(expectedPhases[i]) - actual[i] * MathF.Cos(actualPhases[i])),
                0,
                0.000001f
            );
            Assert.InRange(
                MathF.Abs(expected[i] * MathF.Sin(expectedPhases[i]) - actual[i] * MathF.Sin(actualPhases[i])),
                0,
                0.000001f
            );
        }
    }

    [Fact]
    public void SpectrumComparison_HandlesQuietBinsAndWrappedPhasesButRejectsSignalErrors()
    {
        AssertSpectrum([0.00000006f, 0.5f], [1.72f, MathF.PI], [0.00000005f, 0.5f], [2.92f, -MathF.PI]);
        Assert.ThrowsAny<Xunit.Sdk.XunitException>(() => AssertSpectrum([0.5f], [0f], [0.5f], [0.01f]));
        Assert.ThrowsAny<Xunit.Sdk.XunitException>(() => AssertSpectrum([0.5f], [0f], [0.51f], [0f]));
    }

    private static void Finish(AudioCommandReplay replay)
    {
        float[] buffer = new float[674];
        while (!replay.IsFinished)
            replay.Render(buffer);
    }

    [Fact]
    public void EveryAnalyzerRetainsItsRecordedReadingsAndQueueDrops()
    {
        using var memory = AudioMemory.Create();
        var (log, expected) = Fixture("analysis");
        ulong[] ids = expected.GetProperty("ids").EnumerateArray().Select(value => value.GetUInt64()).ToArray();
        using var replay = AudioCommandReplay.Create(log, memory);
        Assert.Null(replay.Envelope(ids[0]));
        Finish(replay);
        Assert.True(memory.Usage(AudioMemoryCategory.Analysis).ReservedBytes > 0);
        var envelope = replay.Envelope(ids[0])!.Value;
        Assert.Equal(expected.GetProperty("envelope").GetSingle(), envelope.Level);
        Assert.Equal(expected.GetProperty("envelope_sequence").GetUInt64(), envelope.Sequence);
        Assert.Equal(48000u, envelope.SampleRate);
        Assert.Null(replay.Envelope(ids[1]));
        Assert.Null(replay.Loudness(ids[0]));
        var loudness = replay.Loudness(ids[1])!.Value;
        Assert.Equal(expected.GetProperty("momentary_lufs").GetSingle(), loudness.MomentaryLufs);
        var histogram = new AudioLoudnessHistogram();
        Assert.True(replay.ReadLoudnessHistogram(ids[1], histogram));
        Assert.Equal(loudness, histogram.Snapshot);
        Assert.Equal(
            expected.GetProperty("histogram").EnumerateArray().Select(value => value.GetUInt64()),
            histogram.Counts
        );
        var spectrum = new AudioSpectrumSnapshot();
        Assert.True(replay.ReadSpectrum(ids[2], spectrum));
        AssertSpectrum(
            Samples(expected, "spectrum"),
            Samples(expected, "spectrum_phase"),
            spectrum.Magnitudes,
            spectrum.Phases
        );
        Assert.Equal(6, spectrum.FirstBin);
        var magnitudes = spectrum.Magnitudes;
        Assert.True(replay.ReadSpectrum(ids[2], spectrum));
        Assert.Same(magnitudes, spectrum.Magnitudes);
        Assert.False(replay.ReadSpectrum(ids[1], spectrum));
        var constantQ = new AudioConstantQSnapshot();
        Assert.True(replay.ReadConstantQ(ids[3], constantQ));
        Assert.Equal(Samples(expected, "constant_q"), constantQ.Magnitudes);
        Assert.Equal(Samples(expected, "constant_q_phase"), constantQ.Phases);
        var onset = replay.Onset(ids[4])!.Value;
        Assert.Equal(expected.GetProperty("onset_count").GetUInt64(), onset.OnsetCount);
        Assert.Equal(expected.GetProperty("dropped_events").GetUInt64(), onset.DroppedEvents);
        Assert.True(onset.DroppedEvents > 0);
        var detected = replay.PollOnset(ids[4])!.Value;
        Assert.Equal(expected.GetProperty("event_sample").GetUInt64(), detected.DspSample);
        Assert.Equal(expected.GetProperty("event_strength").GetSingle(), detected.Strength);
        Assert.Null(replay.PollOnset(ids[4]));
        Assert.Equal(onset, replay.Onset(ids[4]));
        Assert.Null(replay.Onset(ulong.MaxValue));
        Assert.False(replay.ReadLoudnessHistogram(ulong.MaxValue, histogram));
        replay.Dispose();
        Assert.Equal(0ul, memory.Usage().ReservedBytes);
        Assert.Throws<ObjectDisposedException>(() => replay.Envelope(ids[0]));
        Assert.Throws<ObjectDisposedException>(() => replay.ReadSpectrum(ids[2], spectrum));
    }

    [Fact]
    public void PcmReadsPreserveTimestampsAndDropsAndTakenClipsOutliveReplay()
    {
        using var memory = AudioMemory.Create();
        using var analysisMemory = AudioMemory.Create();
        var (log, expected) = Fixture("recordings");
        ulong pcm = expected.GetProperty("ids")[0].GetUInt64();
        ulong recording = expected.GetProperty("ids")[1].GetUInt64();
        using var replay = AudioCommandReplay.Create(log, memory);
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () => replay.TakeRecording(recording));
        Finish(replay);
        Assert.Equal(new AudioPcmFormat(48000, 2), replay.PcmFormat(pcm));
        Assert.Null(replay.PcmFormat(recording));
        var initial = replay.PcmStatus(pcm)!.Value;
        Assert.Equal(19ul, initial.AvailableFrames);
        Assert.Equal(expected.GetProperty("dropped").GetUInt64(), initial.DroppedFrames);
        Assert.True(initial.DroppedFrames > 0);
        float[] invalid = [99, 99, 99];
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () => replay.ReadPcm(pcm, invalid));
        Assert.Equal(new float[] { 99, 99, 99 }, invalid);
        Assert.Equal(initial, replay.PcmStatus(pcm));
        float[] samples = new float[38];
        var first = replay.ReadPcm(pcm, samples.AsSpan(0, 6));
        var second = replay.ReadPcm(pcm, samples.AsSpan(6));
        Assert.Equal(3, first.Frames);
        Assert.Equal(0ul, first.SourceFrame);
        Assert.Equal(AudioTimestampSource.Dsp, first.TimestampSource);
        Assert.Equal(16, second.Frames);
        Assert.Equal(3ul, second.SourceFrame);
        Assert.Equal(Samples(expected, "pcm"), samples);
        Assert.Equal(0ul, replay.PcmStatus(pcm)!.Value.AvailableFrames);
        Assert.Equal(initial.DroppedFrames, replay.PcmStatus(pcm)!.Value.DroppedFrames);
        Assert.Equal(0, replay.ReadPcm(pcm, samples).Frames);
        Assert.True(memory.Usage(AudioMemoryCategory.Recording).ReservedBytes > 0);
        memory.SetLimit(memory.Usage().ReservedBytes);
        var recorded = replay.TakeRecording(recording);
        using var clip = recorded.Clip;
        Assert.Equal(31ul, recorded.Status.Frames);
        Assert.True(recorded.Status.LimitReached);
        Assert.True(recorded.Status.Finished);
        Assert.Null(replay.RecordingStatus(recording));
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () => replay.TakeRecording(recording));
        replay.Dispose();
        Assert.Equal(0ul, memory.Usage(AudioMemoryCategory.Recording).ReservedBytes);
        Assert.True(memory.Usage(AudioMemoryCategory.Samples).ReservedBytes > 0);
        Assert.Equal(31ul * 2 * sizeof(float), clip.Asset.SampleBytes);
        using var original = AudioClipAsset.Buffered(Samples(expected, "recording"));
        using var actualAnalysis = AudioClipAnalysis.Create(clip.Asset, analysisMemory);
        using var originalAnalysis = AudioClipAnalysis.Create(original.Asset, analysisMemory);
        Assert.Equal(originalAnalysis.Step(), actualAnalysis.Step());
        Assert.Throws<ObjectDisposedException>(() => replay.ReadPcm(pcm, samples));
    }

    [Fact]
    public void FileExportMatchesOriginalWaveAndCanRetryAfterIoFailure()
    {
        using var memory = AudioMemory.Create();
        var (log, expected) = Fixture("file");
        ulong analyzer = expected.GetProperty("analyzer").GetUInt64();
        byte[] wave = expected.GetProperty("wave").EnumerateArray().Select(value => value.GetByte()).ToArray();
        string directory = Path.Combine(Path.GetTempPath(), "acacia-managed-replay-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(directory);
        string path = Path.Combine(directory, "capture.wav");
        try
        {
            using var replay = AudioCommandReplay.Create(log, memory);
            AudioExceptionTests.Refused(AudioError.InvalidParameter, () => replay.ExportCapture(analyzer, path));
            Assert.False(File.Exists(path));
            Finish(replay);
            AudioExceptionTests.Refused(AudioError.IO, () =>
                replay.ExportCapture(analyzer, Path.Combine(directory, "missing", "capture.wav"))
            );
            byte[] sentinel = [1, 2, 3, 4];
            File.WriteAllBytes(path, sentinel);
            ulong recordingBytes = memory.Usage(AudioMemoryCategory.Recording).ReservedBytes;
            memory.SetLimit(recordingBytes, AudioMemoryCategory.Recording);
            AudioExceptionTests.Refused(AudioError.MemoryBudget, () => replay.ExportCapture(analyzer, path));
            Assert.Equal(sentinel, File.ReadAllBytes(path));
            Assert.Equal(recordingBytes, memory.Usage(AudioMemoryCategory.Recording).ReservedBytes);
            memory.SetLimit(ulong.MaxValue, AudioMemoryCategory.Recording);
            for (int i = 0; i < 2; i++)
            {
                var status = replay.ExportCapture(analyzer, path);
                Assert.Equal(37ul, status.Frames);
                Assert.True(status.Finished);
                Assert.Null(status.Error);
                Assert.Equal(wave, File.ReadAllBytes(path));
            }
            AudioExceptionTests.Refused(AudioError.InvalidParameter, () => replay.ExportCapture(ulong.MaxValue, path));
            Assert.Equal(wave, File.ReadAllBytes(path));
        }
        finally
        {
            Directory.Delete(directory, recursive: true);
        }
    }
}
