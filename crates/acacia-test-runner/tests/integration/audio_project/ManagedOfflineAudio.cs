using Acacia.Engine;
using Acacia.Testing;
using System.Runtime.InteropServices;
using System.Text.Json.Serialization;

public sealed class ManagedOfflineAudio
{
    private static readonly int[] Blocks = [1, 513, 17, 4096, 8191, 37];
    private AssetHandle<AudioClipAsset>? clip;
    private AudioVoice? voice;
    private AudioVoiceMonitor? monitor;
    private string? directory;

    [BeforeEach]
    public void Setup(TestContext test)
    {
        AudioMixerSettings requested = ProjectSettings.Get<AudioMixerSettings>();
        AudioPcmFormat format = Audio.MixFormat ?? throw new InvalidOperationException("Missing mixer");
        AudioOutputFormat? output = Audio.OutputFormat;
        Expect.Equal(256, requested.buffer_size);
        Expect.Equal(2, requested.physical_voices);
        Expect.Equal(8, requested.virtual_voices);
        Expect.Equal(AudioOutputMode.Manual, requested.output_mode);
        Expect.SequenceEqual(new[] { "Music", "SFX", "Voice", "UI" },
            requested.buses.Select(bus => bus.name).ToArray());
        test.Observe("environment", new Dictionary<string, object?> {
            ["os"] = RuntimeInformation.OSDescription,
            ["arch"] = RuntimeInformation.ProcessArchitecture.ToString(),
            ["language"] = "csharp",
            ["requested"] = new Dictionary<string, object?> {
                ["sample_rate"] = requested.sample_rate, ["buffer_size"] = requested.buffer_size,
                ["physical_voices"] = requested.physical_voices,
                ["virtual_voices"] = requested.virtual_voices,
                ["command_queue_capacity"] = requested.command_queue_capacity,
                ["stream_ring_ms"] = requested.stream_ring_ms,
                ["stream_decode_frames"] = requested.stream_decode_frames,
                ["output_mode"] = requested.output_mode.ToString(),
                ["bus_names"] = requested.buses.Select(bus => bus.name).ToArray(),
                ["max_stream_voices"] = requested.max_stream_voices,
                ["spatializer"] = requested.spatializer.ToString(),
                ["speed_of_sound"] = requested.speed_of_sound,
            },
            ["effective"] = new Dictionary<string, object?> {
                ["mode"] = Audio.OutputMode == AudioOutputMode.Manual ? "manual" : "realtime",
                ["sample_rate"] = format.SampleRate, ["channels"] = format.Channels,
                ["device"] = output?.DeviceId, ["backend"] = output?.Backend.ToString(),
            },
            ["hardware_coverage"] = "untested", ["hardware_reason"] = "offline scenario",
        });
        Expect.Equal<AudioOutputMode?>(AudioOutputMode.Manual, Audio.OutputMode);
        Expect.True(Audio.OutputFormat is null);
        Expect.Equal(48_000u, format.SampleRate);
        Expect.Equal((ushort)2, format.Channels);
        float[] samples = new float[96_000];
        for (int frame = 0; frame < 48_000; frame++) {
            samples[frame * 2] = 0.125f;
            samples[frame * 2 + 1] = -0.25f;
        }
        clip = AudioClipAsset.Buffered(samples);
        voice = Audio.Play(clip.Asset, new AudioPlayOptions {
            Loop = true, MixMatrix = new AudioChannelMixMatrix(2, 2, [1f, 0f, 0f, 1f]),
        });
        monitor = voice.Value.GetMonitor();
    }

    [AcaciaTest(Fixture = "assets/worlds/audio.acacia", MaxFrames = 30,
        Tags = new[] { "audio", "managed", "offline" })]
    public void OfflineSignal(TestContext test)
    {
        double start = Audio.DspTime;
        AudioBackend? priorFallback = Audio.OutputFallbackBackend;
        AudioPcmFormat? format = Audio.MixFormat;
        try {
            foreach (AudioBackend backend in Enum.GetValues<AudioBackend>()) {
                Audio.OutputFallbackBackend = backend;
                Expect.Equal<AudioBackend?>(backend, Audio.OutputFallbackBackend);
                Expect.Equal(start, Audio.DspTime);
                Expect.Equal(format, Audio.MixFormat);
                Expect.Equal<AudioOutputMode?>(AudioOutputMode.Manual, Audio.OutputMode);
                Expect.True(Audio.OutputFormat is null);
            }
            Audio.OutputFallbackBackend = null;
            Expect.True(Audio.OutputFallbackBackend is null);
        }
        finally {
            Audio.OutputFallbackBackend = priorFallback;
        }
        test.Observe("fallback_policy", new Dictionary<string, object?> {
            ["backend_count"] = Enum.GetValues<AudioBackend>().Length,
            ["cleared"] = true, ["clock_preserved"] = true, ["format_preserved"] = true,
        });
        int frames = 0;
        foreach (int count in Blocks) {
            Signal(Audio.Render(count));
            frames += count;
            Expect.Near(start + frames / 48_000.0, Audio.DspTime, 1e-12);
            test.Observe("render_block", new Dictionary<string, object?> {
                ["frames"] = count, ["dsp_seconds"] = Audio.DspTime,
            });
        }
        double beforePause = Audio.DspTime;
        Audio.Paused = true;
        Expect.SequenceEqual(new float[514], Audio.Render(257));
        Expect.Equal(beforePause, Audio.DspTime);
        Audio.Paused = false;
        Signal(Audio.Render(31));
        frames += 31;
        Expect.Near(start + frames / 48_000.0, Audio.DspTime, 1e-12);
        double drift = monitor!.Read().PlayedSeconds * 48_000 - frames;
        Expect.Near(0, drift, 1e-6);
        AudioDiagnostics diagnostics = Audio.Diagnostics;
        test.Observe("diagnostics", diagnostics, AudioEvidenceJson.Default.AudioDiagnostics);
        Expect.Equal(0ul, diagnostics.CommandsDropped);
        Expect.Equal(0ul, diagnostics.OutputUnderrunFrames);
        test.Observe("signal", new Dictionary<string, object?> {
            ["frames"] = frames, ["channels"] = 2, ["drift_frames"] = drift,
            ["dsp_start_seconds"] = start, ["dsp_end_seconds"] = Audio.DspTime,
            ["clock_pause_verified"] = true, ["left"] = 0.125, ["right"] = -0.25,
        });
    }

    [AcaciaTest(Fixture = "assets/worlds/audio.acacia", MaxFrames = 160,
        Tags = new[] { "audio", "managed", "offline" })]
    public async Task OfflineRecording(TestContext test)
    {
        directory = Path.Combine(Path.GetTempPath(), "acacia-audio-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(directory);
        string path = Path.Combine(directory, "capture.wav");
        AudioMixer.StartCapture(AudioBusId.Master, path,
            new AudioCaptureOptions { Format = AudioCaptureFormat.Float32, BufferMs = 1 });
        List<float> expected = [];
        foreach (int count in Blocks) expected.AddRange(Audio.Render(count));
        AudioMixer.SetCapturePaused(AudioBusId.Master, true);
        Audio.Render(137);
        AudioMixer.SetCapturePaused(AudioBusId.Master, false);
        expected.AddRange(Audio.Render(513));
        AudioCaptureStatus status = AudioMixer.StopCapture(AudioBusId.Master)
            ?? throw new InvalidOperationException("Capture disappeared");
        test.Observe("recording", new Dictionary<string, object?> {
            ["frames"] = status.Frames, ["dropped_frames"] = status.DroppedFrames,
            ["finished"] = status.Finished, ["error"] = status.Error,
            ["paused_frames_omitted"] = 137, ["ring_ms"] = 1, ["format"] = "float32",
        });
        Expect.Equal((ulong)expected.Count / 2, status.Frames);
        Expect.Equal(0ul, status.DroppedFrames);
        Expect.True(status.Finished && status.Error is null);
        Signal(CollectionsMarshal.AsSpan(expected));
        Expect.SequenceEqual(expected, WaveSamples.ReadFloatStereo(path, 48_000));
        test.Artifacts.AttachFile("capture.wav", path);
        StreamProfile.Check(test, path);
        await ManagedProcessors.Check(test, voice!.Value);
        ManagedPcmBuffer.Check(test, voice!.Value);
        BankResidency(test);
        await ManagedBankAssets.Check(test, voice!.Value);
        await ManagedPresets.Check(test, voice!.Value);
    }

    private static void BankResidency(TestContext test)
    {
        AudioBank bank = AudioBanks.Create("managed-residency");
        using var clip = AudioClipAsset.Buffered([0.125f, -0.25f], channels: 1);
        bank.Insert("tone", clip.Asset);
        bank.Pinned = false;
        using AudioBankLease first = bank.Retain();
        using AudioBankLease second = bank.Retain();
        bool unloaded = false;
        try {
            Expect.Equal(bank, first.Bank);
            Expect.Equal(2u, bank.ResidencyLeases);
            AudioBanks.Trim(0);
            Expect.Equal(1u, bank.AssetCount);
            bool removalRejected = false;
            try { bank.RemoveAsset("tone"); }
            catch (InvalidOperationException) { removalRejected = true; }
            Expect.True(removalRejected);
            bank.Unload();
            unloaded = true;
            Expect.True(bank.Unloading);
            bool retainRejected = false;
            try { using var unexpected = bank.Retain(); }
            catch (InvalidOperationException) { retainRejected = true; }
            Expect.True(retainRejected);
            using var retained = bank.Asset<AudioClipAsset>("tone");
            first.Dispose();
            Expect.Equal(1u, bank.ResidencyLeases);
            second.Dispose();
            Expect.False(AudioBanks.List().Contains(bank));
            Expect.Equal(8ul, retained.Asset.SampleBytes);
            test.Observe("bank_residency", new Dictionary<string, object?> {
                ["lease_count"] = 2, ["trim_protected"] = true,
                ["entry_removal_rejected"] = true, ["unload_deferred"] = true,
                ["new_lease_rejected"] = true, ["final_release_unloaded"] = true,
                ["retrieved_clip_preserved"] = true,
            });
        }
        finally {
            if (!unloaded) bank.Unload();
        }
    }

    [AfterEach]
    public async Task Cleanup(TestContext test)
    {
        AudioVoice? stopped = voice;
        try {
            AudioCaptureStatus? status = AudioMixer.StopCapture(AudioBusId.Master);
            Audio.Paused = false;
            if (voice is { } active) {
                active.Stop();
                Audio.Render(256);
                Expect.True(monitor!.Read().IsTerminal);
            }
            Expect.True(status is null || (status.Value.Finished && status.Value.Error is null));
        }
        finally {
            voice = null;
            monitor?.Dispose();
            monitor = null;
            clip?.Dispose();
            clip = null;
            // File attachments are commands consumed by the host between frames.
            await test.Wait.Frames(2);
            if (directory is { } path) {
                Directory.Delete(path, true);
                Expect.False(Directory.Exists(path));
                directory = null;
            }
        }
        if (stopped is { } retired) Expect.False(retired.IsValid);
        test.Observe("cleanup", new Dictionary<string, object?> {
            ["voice_released"] = true, ["device_open"] = Audio.OutputFormat is not null,
            ["capture_closed"] = !AudioMixer.IsCaptureRunning(AudioBusId.Master), ["capture_error"] = null,
            ["managed_handles_released"] = true,
        });
    }

    private static void Signal(ReadOnlySpan<float> samples)
    {
        Expect.True(!samples.IsEmpty && samples.Length % 2 == 0);
        for (int index = 0; index < samples.Length; index++)
            Expect.Near(index % 2 == 0 ? 0.125 : -0.25, samples[index], 0.00001);
    }
}

[JsonSourceGenerationOptions(PropertyNamingPolicy = JsonKnownNamingPolicy.SnakeCaseLower)]
[JsonSerializable(typeof(AudioDiagnostics))]
internal partial class AudioEvidenceJson : JsonSerializerContext;
