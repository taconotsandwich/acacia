using Acacia.Engine;
using Acacia.Testing;
using System.Runtime.InteropServices;
using System.Text.Json.Serialization;
using Acacia.Engine.Audio;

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
        AudioMixerSettingsAsset requested = ProjectSettings.Get<AudioMixerSettingsAsset>();
        AudioPcmFormat format = Audio.MixFormat ?? throw new InvalidOperationException("Missing mixer");
        AudioOutputFormat? output = Audio.OutputFormat;
        Expect.Equal(256, requested.BufferSize);
        Expect.Equal(2, requested.PhysicalVoices);
        Expect.Equal(8, requested.VirtualVoices);
        Expect.Equal(AudioOutputMode.Manual, requested.OutputMode);
        Expect.SequenceEqual(new[] { "Music", "SFX", "Voice", "UI" },
            requested.Buses.Select(bus => bus.Name).ToArray());
        test.Observe("environment", new Dictionary<string, object?> {
            ["os"] = RuntimeInformation.OSDescription,
            ["arch"] = RuntimeInformation.ProcessArchitecture.ToString(),
            ["language"] = "csharp",
            ["requested"] = new Dictionary<string, object?> {
                ["sample_rate"] = requested.SampleRate, ["buffer_size"] = requested.BufferSize,
                ["physical_voices"] = requested.PhysicalVoices,
                ["virtual_voices"] = requested.VirtualVoices,
                ["command_queue_capacity"] = requested.CommandQueueCapacity,
                ["stream_ring_ms"] = requested.StreamRingMs,
                ["stream_decode_frames"] = requested.StreamDecodeFrames,
                ["output_mode"] = requested.OutputMode.ToString(),
                ["bus_names"] = requested.Buses.Select(bus => bus.Name).ToArray(),
                ["max_stream_voices"] = requested.MaxStreamVoices,
                ["spatializer"] = requested.Spatializer.ToString(),
                ["speed_of_sound"] = requested.SpeedOfSound,
            },
            ["effective"] = new Dictionary<string, object?> {
                ["mode"] = Audio.OutputMode == AudioOutputMode.Manual ? "manual" : "realtime",
                ["sample_rate"] = format.SampleRate, ["channels"] = format.Channels,
                ["device"] = output?.DeviceId, ["backend"] = output?.Backend.ToString(),
            },
            ["hardware_coverage"] = "untested", ["hardware_reason"] = "offline scenario",
        });
        Expect.Equal<AudioOutputMode?>(AudioOutputMode.Manual, Audio.OutputMode);
        Expect.IsTrue(Audio.OutputFormat is null);
        Expect.Equal(48_000u, format.SampleRate);
        Expect.Equal((ushort)2, format.Channels);
        float[] samples = new float[96_000];
        for (int frame = 0; frame < 48_000; frame++) {
            samples[frame * 2] = 0.125f;
            samples[frame * 2 + 1] = -0.25f;
        }
        clip = AudioClipAsset.Buffered(samples);
        voice = Audio.Play(clip.Asset, new AudioPlayOptions {
            Looping = true, MixMatrix = new AudioChannelMixMatrix(2, 2, [1f, 0f, 0f, 1f]),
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
                Expect.IsTrue(Audio.OutputFormat is null);
            }
            Audio.OutputFallbackBackend = null;
            Expect.IsTrue(Audio.OutputFallbackBackend is null);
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
        double drift = monitor!.PlayedSeconds * 48_000 - frames;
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
        ManagedTimePitch.Check(test, voice!.Value);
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
        Expect.IsTrue(status.Finished && status.Error is null);
        Signal(CollectionsMarshal.AsSpan(expected));
        Expect.SequenceEqual(expected, WaveSamples.ReadFloatStereo(path, 48_000));
        test.Artifacts.AttachFile("capture.wav", path);
        StreamProfile.Check(test, path);
        await ManagedProcessors.Check(test, voice!.Value);
        ManagedPcmBuffer.Check(test, voice!.Value);
        BankResidency(test);
        await ManagedBankAssets.Check(test, voice!.Value);
        await ManagedPresets.Check(test, voice!.Value);
        ManagedLiveUpdates.Check(test, voice!.Value);
        ManagedMultiband.Check(test, voice!.Value);
        CustomAttenuation(test);
    }

    private void CustomAttenuation(TestContext test)
    {
        voice!.Value.Pause();
        Audio.Render(256);
        using var sample = AudioClipAsset.Buffered(Enumerable.Repeat(0.25f, 1024).ToArray(), channels: 1);
        try {
            foreach (bool spatial3D in new[] { false, true }) {
                float[] Render(AudioAttenuation attenuation) {
                    var options = new AudioPlayOptions {
                        Looping = true, Spatializer = AudioSpatializer.Panning, Attenuation = attenuation,
                        Placement = spatial3D
                            ? AudioPlacement.At3D(new System.Numerics.Vector3(0f, 0f, 6f))
                            : AudioPlacement.At2D(new System.Numerics.Vector2(0f, 6f)),
                    };
                    AudioVoice spatial = Audio.Play(sample.Asset, options);
                    try {
                        if (attenuation.Model is AudioAttenuationMode.Custom { Curve: AudioAttenuationPoint[] caller })
                            Array.Fill(caller, new AudioAttenuationPoint(float.NaN, float.NaN));
                        GC.Collect();
                        Audio.Render(256);
                        return Audio.Render(64);
                    }
                    finally { spatial.Stop(); Audio.Render(256); }
                }
                var falloff = new AudioAttenuation { MaxDistance = 20f, Model = new AudioAttenuationMode.Linear() };
                float[] reference = Render(falloff);
                float[] custom = Render(falloff with {
                    Model = new AudioAttenuationMode.Custom(new AudioAttenuationPoint[] { new(1f, 1f), new(11f, 0.25f) }),
                });
                Expect.IsTrue(reference.Any(value => Math.Abs(value) > 0.01f));
                for (int index = 0; index < reference.Length; index++)
                    Expect.Near(reference[index] * (0.625 / (14.0 / 19.0)), custom[index], 0.00001);
                var spawn = new AudioSpawnOptions { AutoPlay = false };
                if (spatial3D) {
                    AudioSource3D source = Audio.Spawn3D(sample.Asset, spawn);
                    try { CheckSource(() => source.Attenuation, value => source.Attenuation = value,
                        options => source.Play(options), () => source.Volume = 1f); }
                    finally { source.StopAll(); source.Node.Destroy(); Audio.Render(256); }
                }
                else {
                    AudioSource2D source = Audio.Spawn2D(sample.Asset, spawn);
                    try { CheckSource(() => source.Attenuation, value => source.Attenuation = value,
                        options => source.Play(options), () => source.Volume = 1f); }
                    finally { source.StopAll(); source.Node.Destroy(); Audio.Render(256); }
                }
            }
            test.Observe("custom_attenuation", new Dictionary<string, object?> {
                ["two_dimensional_gain"] = true, ["three_dimensional_gain"] = true,
                ["caller_buffer_released"] = true, ["interpolated_gain"] = 0.625,
                ["source_curve_roundtrip"] = true, ["source_inherited_gain"] = true,
            });
        }
        finally { voice!.Value.Resume(); Audio.Render(256); }

        static void CheckSource(Func<AudioAttenuation> read, Action<AudioAttenuation> write,
            Func<AudioPlayOptions, AudioVoice> play, Action editVolume)
        {
            float[] Render() {
                AudioVoice instance = play(new AudioPlayOptions { Looping = true, Spatializer = AudioSpatializer.Panning });
                try { Audio.Render(256); return Audio.Render(64); }
                finally { instance.Stop(); Audio.Render(256); }
            }
            IReadOnlyList<AudioAttenuationPoint> Points() => ((AudioAttenuationMode.Custom)read().Model).Curve;
            write(new AudioAttenuation { Model = new AudioAttenuationMode.Linear() });
            float[] reference = Render();
            AudioAttenuationPoint[] points = [new(1f, 0.5f), new(11f, 0.25f)];
            write(new AudioAttenuation { Model = new AudioAttenuationMode.Custom(points) });
            Array.Fill(points, new AudioAttenuationPoint(float.NaN, float.NaN));
            editVolume();
            GC.Collect();
            Expect.SequenceEqual(new AudioAttenuationPoint[] { new(1f, 0.5f), new(11f, 0.25f) }, Points());
            if (Points() is AudioAttenuationPoint[] copy) Array.Fill(copy, new(1f, 0f));
            Expect.Equal(new AudioAttenuationPoint(1f, 0.5f), Points()[0]);
            float[] custom = Render();
            Expect.IsTrue(reference.Any(value => Math.Abs(value) > 0.01f));
            for (int index = 0; index < reference.Length; index++)
                Expect.Near(reference[index] * 0.5, custom[index], 0.00001);
            write(new AudioAttenuation());
            Expect.IsTrue(read().Model is not AudioAttenuationMode.Custom);
        }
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
            Expect.IsTrue(removalRejected);
            bank.Unload();
            unloaded = true;
            Expect.IsTrue(bank.Unloading);
            bool retainRejected = false;
            try { using var unexpected = bank.Retain(); }
            catch (InvalidOperationException) { retainRejected = true; }
            Expect.IsTrue(retainRejected);
            using var retained = bank.Asset<AudioClipAsset>("tone");
            first.Dispose();
            Expect.Equal(1u, bank.ResidencyLeases);
            second.Dispose();
            Expect.IsFalse(AudioBanks.List().Contains(bank));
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
                Expect.IsTrue(monitor!.Read().IsTerminal);
            }
            Expect.IsTrue(status is null || (status.Value.Finished && status.Value.Error is null));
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
                Expect.IsFalse(Directory.Exists(path));
                directory = null;
            }
        }
        if (stopped is { } retired) Expect.IsFalse(retired.IsValid);
        test.Observe("cleanup", new Dictionary<string, object?> {
            ["voice_released"] = true, ["device_open"] = Audio.OutputFormat is not null,
            ["capture_closed"] = !AudioMixer.IsCaptureRunning(AudioBusId.Master), ["capture_error"] = null,
            ["managed_handles_released"] = true,
        });
    }

    private static void Signal(ReadOnlySpan<float> samples)
    {
        Expect.IsTrue(!samples.IsEmpty && samples.Length % 2 == 0);
        for (int index = 0; index < samples.Length; index++)
            Expect.Near(index % 2 == 0 ? 0.125 : -0.25, samples[index], 0.00001);
    }
}

[JsonSourceGenerationOptions(PropertyNamingPolicy = JsonKnownNamingPolicy.SnakeCaseLower)]
[JsonSerializable(typeof(AudioDiagnostics))]
internal partial class AudioEvidenceJson : JsonSerializerContext;
