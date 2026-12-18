using Acacia.Engine;
using Acacia.Testing;
using System.Diagnostics;
using System.Runtime.InteropServices;
using Acacia.Engine.Audio;

public sealed class ManagedAppleAudio
{
    private AssetHandle<AudioClipAsset>? clip;
    private AssetHandle<AudioClipAsset>? take;
    private AudioVoice? voice;
    private AudioVoice? recordedVoice;
    private AudioVoiceMonitor? monitor;
    private AudioRecording? recording;
    private readonly List<IDisposable> subscriptions = [];
    private int changes;
    private int failures;
    private float previousVolume;
    private AppleCapture? capture;
    private ulong inputCheckpoint;

    [BeforeEach]
    public void Setup(TestContext test)
    {
        AudioBackendInfo capability = AudioBackends.List().Single(info => info.Backend == AudioBackend.Phase);
        test.Observe("capability", new Dictionary<string, object?> {
            ["compiled"] = capability.Compiled, ["available"] = capability.Available,
            ["input"] = capability.Input, ["output"] = capability.Output,
        });
        Expect.IsTrue(capability.Compiled && capability.Available && capability.Output && !capability.Input);
        AudioDevices.Refresh();
        test.Observe("environment", new Dictionary<string, object?> {
            ["os"] = RuntimeInformation.OSDescription, ["arch"] = RuntimeInformation.ProcessArchitecture.ToString(),
            ["speaker_muted"] = true,
            ["default_routes"] = AudioDevices.List().Where(device => device.IsDefault)
                .Select(device => new Dictionary<string, object?> {
                    ["id"] = device.Id, ["name"] = device.Name, ["backend"] = device.Backend.Id(),
                    ["channels"] = device.Channels, ["sample_rate"] = device.SampleRate,
                }).ToArray(),
            ["input_coverage"] = "reported by the selected output or duplex case",
        });
        subscriptions.Add(Audio.OnOutputDeviceChanged(() => changes++));
        subscriptions.Add(Audio.OnOutputDeviceFailed(() => {
            failures++;
            test.Observe("output_failure", new Dictionary<string, object?> {
                ["error"] = Audio.OutputError, ["session_error"] = Audio.SessionError,
                ["session_state"] = Audio.SessionState.ToString(), ["dsp_seconds"] = Audio.DspTime,
            });
        }));
        float[] pcm = new float[96_000];
        for (int frame = 0; frame < 48_000; frame++) {
            pcm[frame * 2] = 0.125f;
            pcm[frame * 2 + 1] = -0.25f;
        }
        previousVolume = Audio.MasterVolume;
        Audio.MasterVolume = 0;
        clip = AudioClipAsset.Buffered(pcm);
        voice = Audio.Play(clip.Asset, Options());
        monitor = voice.Value.GetMonitor();
        Audio.OutputFallbackBackend = null;
        Audio.SwitchOutputDevice(null, AudioBackend.Phase);
    }

    [AcaciaTest(Fixture = "assets/worlds/audio.acacia", MaxFrames = 10_000,
        Tags = new[] { "audio", "managed", "apple-output" })]
    public Task AppleOutputLifecycle(TestContext test) => Lifecycle(test, false);

    [AcaciaTest(Fixture = "assets/worlds/audio.acacia", MaxFrames = 10_000, TimeoutMilliseconds = 90_000,
        Tags = new[] { "audio", "managed", "apple-duplex" })]
    public Task AppleDuplexLifecycle(TestContext test) => Lifecycle(test, true);

    private async Task Lifecycle(TestContext test, bool duplex)
    {
        await Until(test, "opening", () => Ready(AudioBackend.Phase, 0));
        ObserveOutput(test, 0, 0);
        if (duplex) {
            AudioInput.RequestPermission();
            await Until(test, "microphone_permission", () => {
                if (AudioInput.Permission == AudioInputPermission.Denied)
                    throw new InvalidOperationException("Microphone permission denied");
                return AudioInput.Permission == AudioInputPermission.Granted;
            }, 60);
            capture = new AppleCapture();
            await Until(test, "capture", () => capture.Ready(0) && capture.RecordingReady);
            capture.FinishRecording(test);
            capture.Observe(test, "initial");
        }
        recording = AudioMixer.StartRecording(AudioBusId.Master, new AudioRecordingOptions { MaxFrames = 16_000 });
        await Until(test, "recording", () => recording.Status.Frames >= 2048);
        AudioRecordedClip recorded = recording.Finish();
        recording.Dispose();
        recording = null;
        take = recorded.Clip;
        Expect.IsTrue(recorded.Status.Finished && recorded.Status.Frames >= 2048);
        Expect.Equal(0ul, recorded.Status.DroppedFrames);
        Expect.Equal(recorded.Status.Frames * 8, take.Asset.SampleBytes);

        double dspBefore = Audio.DspTime, voiceBefore = monitor!.Read().PlayedSeconds;
        Audio.SetOutputMode(AudioOutputMode.Manual);
        await Until(test, "manual", Manual);
        AudioInputPosition? inputPosition = capture?.Session.Position;
        if (capture is not null) Expect.IsTrue(capture.Session.IsSuspended);
        double manualBefore = Audio.DspTime;
        Expect.IsTrue(Audio.Render(137).All(sample => sample == 0));
        Expect.Near(manualBefore + 137.0 / 48_000, Audio.DspTime, 1e-12);
        test.Observe("switch", new Dictionary<string, object?> {
            ["manual_frames"] = 137, ["clock_preserved"] = manualBefore >= dspBefore,
        });

        // Inspect the recorded clip through the public playback API. Only
        // unmute once physical output is closed and the original voice paused.
        voice!.Value.Pause();
        Audio.MasterVolume = 1;
        await Until(test, "pause_queue_drain", () => {
            float[] rendered = Audio.Render(256);
            return monitor.Read().State == AudioRenderState.Paused && rendered.All(sample => sample == 0);
        });
        recordedVoice = Audio.Play(take.Asset, Options());
        int matchingFrames = 0;
        using (AudioVoiceMonitor takeMonitor = recordedVoice.Value.GetMonitor()) {
            await Until(test, "recorded_signal", () => {
                float[] rendered = Audio.Render(128);
                for (int frame = 0; frame < 128; frame++) {
                    bool matches = Math.Abs(rendered[frame * 2] - 0.125f) < 0.00001f
                        && Math.Abs(rendered[frame * 2 + 1] + 0.25f) < 0.00001f;
                    matchingFrames = matches ? matchingFrames + 1 : 0;
                }
                return matchingFrames >= 512 && takeMonitor.Read().PlayedSeconds >= 512.0 / 48_000;
            });
        }
        test.Observe("recording", new Dictionary<string, object?> {
            ["frames"] = recorded.Status.Frames, ["dropped_frames"] = recorded.Status.DroppedFrames,
            ["finished"] = recorded.Status.Finished, ["signal_verified"] = true,
            ["source"] = "master bus during PHASE playback",
        });
        recordedVoice.Value.Stop();
        Audio.MasterVolume = 0;
        voice.Value.Resume();
        await Until(test, "mute_queue_drain", () => Audio.Render(256).All(sample => sample == 0));
        if (capture is not null) {
            Expect.Equal(inputPosition!.Value, capture.Session.Position);
            inputCheckpoint = capture.Session.Position.Captured;
            test.Observe("input_suspension", new Dictionary<string, object?> { ["verified"] = true });
        }

        Audio.SwitchOutputDevice(null, AudioBackend.CoreAudio);
        await Until(test, "coreaudio", () => Ready(AudioBackend.CoreAudio, voiceBefore));
        ObserveOutput(test, dspBefore, voiceBefore);
        capture?.Observe(test, "after_coreaudio");
        Expect.IsFalse(recordedVoice.Value.IsValid);
        recordedVoice = null;
        take.Dispose();
        take = null;
        dspBefore = Audio.DspTime;
        voiceBefore = monitor.Read().PlayedSeconds;
        inputCheckpoint = capture?.Session.Position.Captured ?? 0;
        Audio.SwitchOutputDevice(null, AudioBackend.Phase);
        await Until(test, "phase", () => Ready(AudioBackend.Phase, voiceBefore));
        ObserveOutput(test, dspBefore, voiceBefore);
        capture?.Observe(test, "after_phase");
        if (capture is not null) {
            if (OperatingSystem.IsIOS()) {
                Expect.Equal(0, failures);
                await AppleSession.Check(test, capture, monitor);
                Expect.Equal(2, failures);
            }
            capture.Stop();
            capture.Dispose();
            capture = null;
            if (OperatingSystem.IsIOS()) {
                double processingStart = Audio.DspTime;
                Audio.SwitchOutputDevice(null, AudioBackend.CoreAudio);
                await Until(test, "processing_output", () => Audio.OutputFormat is { Backend: AudioBackend.CoreAudio }
                    && Audio.OutputError is null && Audio.DspTime > processingStart + 0.05);
                await AppleProcessing.Check(test);
                Expect.Equal(AudioRenderState.Playing, monitor.Read().State);
            }
        }

        voice.Value.Stop();
        Audio.SetOutputMode(AudioOutputMode.Manual);
        await Until(test, "closing", Manual);
        await Until(test, "voice_stopped", () => {
            Audio.Render(256);
            return monitor.Read().IsTerminal;
        });
        await test.Wait.Frames(2);
        Expect.IsFalse(voice.Value.IsValid);
        Expect.IsTrue(Audio.OutputFormat is null);
        voice = null;
        Audio.MasterVolume = previousVolume;
        test.Observe("cleanup", new Dictionary<string, object?> {
            ["voice_released"] = true, ["device_open"] = false, ["capture_closed"] = true,
        });
    }

    private bool Ready(AudioBackend backend, double position) => Audio.OutputFormat is { } output
        && output.Backend == backend && Audio.OutputError is null
        && monitor!.Read().PlayedSeconds > position + 0.05
        && (capture is null || capture.Ready(inputCheckpoint));

    private static bool Manual() => Audio.OutputMode == AudioOutputMode.Manual && !Audio.OutputModePending;

    private void ObserveOutput(TestContext test, double dspBefore, double voiceBefore)
    {
        AudioOutputFormat format = Audio.OutputFormat ?? throw new InvalidOperationException("Output format is missing");
        Expect.IsTrue(Audio.DspTime >= dspBefore && monitor!.Read().PlayedSeconds >= voiceBefore);
        Expect.Equal(AudioRenderState.Playing, monitor!.Read().State);
        test.Observe("output", new Dictionary<string, object?> {
            ["backend"] = format.Backend.Id(), ["device"] = format.DeviceId, ["device_name"] = format.DeviceName,
            ["sample_rate"] = format.SampleRate, ["channels"] = format.Channels,
            ["latency_frames"] = AudioClock.OutputLatencyFrames, ["dsp_seconds"] = Audio.DspTime,
        });
        test.Observe("diagnostics", Audio.Diagnostics, AudioEvidenceJson.Default.AudioDiagnostics);
    }

    private static AudioPlayOptions Options() => new() {
        Looping = true, MixMatrix = new AudioChannelMixMatrix(2, 2, [1f, 0f, 0f, 1f]),
    };

    private async Task Until(TestContext test, string phase, Func<bool> ready, int seconds = 8)
    {
        var elapsed = Stopwatch.StartNew();
        while (true) {
            if (capture is not null && capture.Session.IsCapturing && !capture.Session.IsSuspended) capture.Drain();
            if (ready()) return;
            if (elapsed.Elapsed > TimeSpan.FromSeconds(seconds)) {
                test.Observe("timeout", new Dictionary<string, object?> {
                    ["phase"] = phase, ["output_error"] = Audio.OutputError,
                });
                throw new InvalidOperationException($"Packaged PHASE audio timed out in {phase}");
            }
            Thread.Sleep(5);
            await test.Wait.Frames(1);
        }
    }

    [AfterEach]
    public void Cleanup(TestContext test)
    {
        try {
            recording?.Dispose();
            recording = null;
            capture?.Dispose();
            capture = null;
            if (recordedVoice is { IsValid: true } playingTake) playingTake.Stop();
            recordedVoice = null;
            if (voice is { IsValid: true } playingVoice) playingVoice.Stop();
            voice = null;
            Audio.SetOutputMode(AudioOutputMode.Manual);
        }
        finally {
            monitor?.Dispose();
            monitor = null;
            take?.Dispose();
            take = null;
            clip?.Dispose();
            clip = null;
            foreach (IDisposable subscription in subscriptions) subscription.Dispose();
            subscriptions.Clear();
            test.Observe("notices", new Dictionary<string, object?> { ["changed"] = changes, ["failed"] = failures });
        }
    }
}
