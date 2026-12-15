using Acacia.Engine;
using Acacia.Testing;
using System.Diagnostics;

public sealed class ManagedLiveAudio
{
    private LiveFixture? fixture;
    private AssetHandle<AudioClipAsset>? clip;
    private AssetHandle<AudioClipAsset>? take;
    private AudioVoice? voice;
    private AudioVoice? recordedVoice;
    private AudioVoiceMonitor? monitor;
    private AudioInputSession? capture;
    private AudioRecording? recording;
    private readonly List<IDisposable> subscriptions = [];
    private readonly List<Dictionary<string, object?>> notices = [];
    private int changes;
    private int failures;

    [BeforeEach]
    public void Setup(TestContext test)
    {
        fixture = new LiveFixture();
        subscriptions.Add(Audio.OnOutputDeviceChanged(() => {
            changes++;
            Notice(test, "output_device_changed");
        }));
        subscriptions.Add(Audio.OnOutputDeviceFailed(() => {
            failures++;
            Notice(test, "output_device_failed");
        }));
        subscriptions.Add(Audio.OnSessionStateChanged(change => Notice(test, "session_" + change.State)));
        float[] pcm = new float[96_000];
        for (int frame = 0; frame < 48_000; frame++) {
            pcm[frame * 2] = 0.125f;
            pcm[frame * 2 + 1] = -0.25f;
        }
        clip = AudioClipAsset.Buffered(pcm);
        voice = Audio.Play(clip.Asset, Options(true));
        monitor = voice.Value.GetMonitor();
        Audio.SwitchOutputDevice(fixture.Output, fixture.Backend);
    }

    [AcaciaTest(Fixture = "assets/worlds/audio.acacia", MaxFrames = 10_000,
        Tags = new[] { "audio", "managed", "live" })]
    public async Task LiveLifecycle(TestContext test)
    {
        await Until(test, "opening", Ready);
        using AudioMemory memory = AudioMemory.FromRuntime();
        capture = AudioInput.Open(new AudioInputOptions {
            Device = fixture!.Input, Channels = 2, SampleRate = 48_000, BufferSize = 256,
        }, memory);
        subscriptions.Add(capture.OnDeviceLost(() => Notice(test, "input_device_lost")));
        fixture.Control("connect");
        await Signal(test, "initial");

        recording = capture.StartRecording(new AudioRecordingOptions { MaxFrames = 48_000 });
        var probe = new LiveInputProbe(capture);
        await Until(test, "recording", () => {
            probe.Drain();
            return recording.Status.Frames >= 2048;
        });
        AudioRecordedClip recorded = recording.Finish();
        recording.Dispose();
        recording = null;
        take = recorded.Clip;
        Expect.True(recorded.Status.Finished && recorded.Status.Frames >= 2048);
        Expect.Equal(0ul, recorded.Status.DroppedFrames);
        Expect.Equal(recorded.Status.Frames * 8, take.Asset.SampleBytes);
        test.Observe("recording", recorded.Status, LiveEvidenceJson.Default.AudioRecordingStatus);

        double dspBefore = Audio.DspTime, voiceBefore = monitor!.Read().PlayedSeconds;
        Audio.SetOutputMode(AudioOutputMode.Manual);
        await Until(test, "manual", () => Audio.OutputMode == AudioOutputMode.Manual && !Audio.OutputModePending);
        Expect.True(capture.IsSuspended);
        AudioInputPosition position = capture.Position;
        double manualBefore = Audio.DspTime;
        voice!.Value.Pause();
        float[] rendered = Audio.Render(512);
        Expect.Near(manualBefore + 512.0 / 48_000, Audio.DspTime, 1e-12);
        double manualAfter = Audio.DspTime;
        // The output queue preserves PCM rendered before Pause. Drain it to
        // silence before checking the take, so the original voice cannot make
        // a broken recording appear to play correctly.
        ulong pauseDrainFrames = 0;
        await Until(test, "recording_queue_drain", () => {
            rendered = Audio.Render(256);
            pauseDrainFrames += 256;
            return monitor.Read().State == AudioRenderState.Paused
                && rendered.All(sample => sample == 0);
        });
        recordedVoice = Audio.Play(take.Asset, Options(false));
        ulong takeRenderFrames = 0;
        int takeMatchingFrames = 0;
        using (AudioVoiceMonitor takeMonitor = recordedVoice.Value.GetMonitor()) {
            await Until(test, "recorded_clip_playback", () => {
                rendered = Audio.Render(128);
                takeRenderFrames += 128;
                for (int frame = 0; frame < 128; frame++) {
                    bool matches = Math.Abs(rendered[frame * 2] - 0.125f) < 0.001f
                        && Math.Abs(rendered[frame * 2 + 1] + 0.25f) < 0.001f;
                    takeMatchingFrames = matches ? takeMatchingFrames + 1 : 0;
                }
                return takeMatchingFrames >= 512 && takeMonitor.Read().PlayedSeconds >= 512.0 / 48_000;
            });
        }
        recordedVoice.Value.Stop();
        voice.Value.Resume();
        Expect.Equal(position, capture.Position);
        test.Observe("switch", new Dictionary<string, object?> {
            ["manual_frames"] = 512, ["input_suspended"] = true,
            ["dsp_before_seconds"] = manualBefore, ["dsp_after_seconds"] = manualAfter,
            ["recorded_clip_signal_verified"] = true,
            ["pause_drain_frames"] = pauseDrainFrames, ["take_render_frames"] = takeRenderFrames,
            ["take_matching_frames"] = takeMatchingFrames,
        });
        Audio.SwitchOutputDevice(fixture.Output, fixture.Backend);
        await Until(test, "reopening", Ready);
        fixture.Control("connect");
        await Signal(test, "after_switch");
        Preserved(dspBefore, voiceBefore);
        Expect.False(recordedVoice.Value.IsValid);
        recordedVoice = null;
        take.Dispose();
        take = null;

        dspBefore = Audio.DspTime;
        voiceBefore = monitor.Read().PlayedSeconds;
        int beforeChanges = changes, beforeFailures = failures;
        if (fixture.Backend == AudioBackend.Jack) {
            fixture.Control("restart", 44_100);
        } else {
            fixture.Control("stop", crash: true);
            await Until(test, "disconnected", () => failures > beforeFailures);
            fixture.Control("start", 44_100);
        }
        await Until(test, "recovering", () => changes > beforeChanges && Ready());
        fixture.Control("connect");
        await Signal(test, "after_recovery");
        Preserved(dspBefore, voiceBefore);

        capture.Stop();
        Expect.False(capture.IsCapturing);
        capture.Dispose();
        capture = null;
        voice.Value.Stop();
        Audio.SetOutputMode(AudioOutputMode.Manual);
        await Until(test, "closing", () => Audio.OutputMode == AudioOutputMode.Manual && !Audio.OutputModePending);
        ulong drainedFrames = 0;
        await Until(test, "voice_stopped", () => {
            Audio.Render(256);
            drainedFrames += 256;
            return monitor.Read().IsTerminal;
        });
        await test.Wait.Frames(2);
        Expect.False(voice.Value.IsValid);
        voice = null;
        await Until(test, "server_cleanup", () => fixture.Released().Released);
        Expect.True(Audio.OutputFormat is null);
        test.Observe("cleanup", new Dictionary<string, object?> {
            ["voice_released"] = true, ["capture_closed"] = true, ["device_open"] = false,
            ["stop_drain_frames"] = drainedFrames,
            ["server_resources"] = fixture.Released().State,
        });
    }

    private bool Ready() => Audio.OutputFormat is { } output && output.Backend == fixture!.Backend && Audio.OutputError is null
        && (capture is null || (capture.IsCapturing && !capture.IsSuspended && capture.Error is null));

    private async Task Signal(TestContext test, string phase)
    {
        var probe = new LiveInputProbe(capture!);
        await Until(test, phase, probe.Drain);
        probe.Observe(test, phase);
        fixture!.Observe(test, capture!, phase);
    }

    private void Preserved(double dspBefore, double voiceBefore)
    {
        Expect.True(Audio.DspTime >= dspBefore);
        Expect.True(monitor!.Read().PlayedSeconds >= voiceBefore);
        Expect.Equal(AudioRenderState.Playing, monitor.Read().State);
    }

    private async Task Until(TestContext test, string phase, Func<bool> ready)
    {
        var elapsed = Stopwatch.StartNew();
        while (!ready()) {
            if (elapsed.Elapsed > TimeSpan.FromSeconds(8)) {
                test.Observe("timeout", new Dictionary<string, object?> {
                    ["phase"] = phase, ["output_error"] = Audio.OutputError,
                    ["input_error"] = capture?.Error,
                });
                throw new InvalidOperationException($"Audio lifecycle timed out in {phase}");
            }
            Thread.Sleep(5);
            await test.Wait.Frames(1);
        }
    }

    private void Notice(TestContext test, string notice) => notices.Add(new() {
        ["frame"] = test.Frame, ["fixed_tick"] = test.FixedTick,
        ["notice"] = notice, ["dsp_seconds"] = Audio.DspTime,
        ["output_error"] = Audio.OutputError, ["input_error"] = capture?.Error,
    });

    private static AudioPlayOptions Options(bool looping) => new() {
        Looping = looping, MixMatrix = new AudioChannelMixMatrix(2, 2, [1f, 0f, 0f, 1f]),
    };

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
        }
        test.Observe("notices", notices);
        test.Observe("managed_cleanup", new Dictionary<string, object?> {
            ["handles_released"] = true, ["subscriptions_released"] = true,
        });
    }
}
