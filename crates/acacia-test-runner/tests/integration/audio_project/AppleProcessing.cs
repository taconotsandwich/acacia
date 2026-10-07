using Acacia.Engine;
using Acacia.Testing;
using System.Diagnostics;
using Mode = Acacia.Engine.AudioInputProcessingMode;
using State = Acacia.Engine.AudioInputProcessingState;

internal static class AppleProcessing
{
    internal static async Task Check(TestContext test)
    {
        AudioInputProcessingCapabilities capabilities = AudioInput.ProcessingCapabilities;
        Expect.True(capabilities.EchoCancellation && capabilities.NoiseSuppression && capabilities.AutomaticGainControl);
        using (AudioInputSession raw = Open(All(Mode.RequireDisabled))) {
            await Read(test, raw, "strict_raw", State.Disabled, State.Disabled);
            using (AudioInputSession preferred = Open(All(Mode.Preferred))) {
                await Read(test, preferred, "preferred_fallback", State.Disabled, State.Disabled);
                bool rejected = false;
                try { using AudioInputSession conflict = Open(All(Mode.Required)); }
                catch (InvalidOperationException error) {
                    Expect.True(error.Message.Contains("another input requires the opposite session-wide setting", StringComparison.Ordinal));
                    rejected = true;
                    test.Observe("processing_conflict", new Dictionary<string, object?> {
                        ["rejected"] = true, ["error"] = error.Message,
                    });
                }
                Expect.True(rejected, "Conflicting required processing must reject the new session");
            }
            await Read(test, raw, "raw_survives_conflict", State.Disabled, State.Disabled);
        }
        State gain;
        using (AudioInputSession voice = Open(new(Mode.Required, Mode.Required, Mode.Disabled)))
            gain = await Read(test, voice, "voice_processing", State.Enabled, null);
        bool confirmed = gain != State.Unknown;
        test.Observe("processing_support", new Dictionary<string, object?> {
            ["agc_readback_confirmed"] = confirmed,
            ["agc_state"] = gain.ToString().ToLowerInvariant(),
            ["acoustic_coverage"] = "untested",
        });
        if (confirmed) {
            using (AudioInputSession voice = Open(new(Mode.Required, Mode.Required, Mode.RequireDisabled)))
                await Read(test, voice, "voice_without_gain", State.Enabled, State.Disabled);
            using (AudioInputSession voice = Open(All(Mode.Required)))
                await Read(test, voice, "voice_with_gain", State.Enabled, State.Enabled);
        } else {
            RequireGainRejection(test, Mode.RequireDisabled, "disabled");
            RequireGainRejection(test, Mode.Required, "enabled");
        }
        using (AudioInputSession raw = Open(default))
            await Read(test, raw, "raw_restored", State.Disabled, State.Disabled);
    }

    private static AudioInputProcessingOptions All(Mode mode) => new(mode, mode, mode);
    private static AudioInputSession Open(AudioInputProcessingOptions processing)
    {
        using AudioMemory memory = AudioMemory.FromRuntime();
        return AudioInput.Open(new() {
            Channels = 1, SampleRate = 48_000, Processing = processing,
        }, memory);
    }

    private static void RequireGainRejection(TestContext test, Mode gain, string requested)
    {
        bool rejected = false;
        try { using AudioInputSession voice = Open(new(Mode.Required, Mode.Required, gain)); }
        catch (InvalidOperationException error) {
            Expect.True(error.Message.Contains(
                "automatic_gain_control: the device did not confirm the required processing setting", StringComparison.Ordinal));
            rejected = true;
            test.Observe("processing_requirement", new Dictionary<string, object?> {
                ["requested"] = requested, ["rejected"] = true, ["error"] = error.Message,
            });
        }
        Expect.True(rejected, "Unverified required AGC settings must reject the new session");
    }

    private static async Task<State> Read(TestContext test, AudioInputSession session, string phase, State echo, State? gain)
    {
        var timer = Stopwatch.StartNew();
        float[] samples = new float[1024];
        ulong after = session.Position.Captured;
        int frames = 0;
        while (frames < 2048) {
            Expect.True(session.IsCapturing && session.Error is null, session.Error ?? "Capture stopped");
            AudioPcmRead read = session.Read(samples);
            for (int frame = 0; frame < read.Frames; frame++) Expect.True(float.IsFinite(samples[frame]));
            if (read.SourceFrame >= after) frames += read.Frames;
            if (timer.Elapsed > TimeSpan.FromSeconds(8))
                throw new InvalidOperationException($"Processing capture timed out: {phase}, {session.Error}");
            Thread.Sleep(5);
            await test.Wait.Frames(1);
        }
        AudioInputProcessingStatus actual = session.ProcessingStatus
            ?? throw new InvalidOperationException("Processing status is missing");
        Expect.Equal(echo, actual.EchoCancellation);
        Expect.Equal(echo, actual.NoiseSuppression);
        if (gain is { } expectedGain) Expect.Equal(expectedGain, actual.AutomaticGainControl);
        Expect.False(session.IsSuspended);
        test.Observe("processing", new Dictionary<string, object?> {
            ["phase"] = phase, ["frames"] = frames,
            ["echo_cancellation"] = actual.EchoCancellation.ToString().ToLowerInvariant(),
            ["noise_suppression"] = actual.NoiseSuppression.ToString().ToLowerInvariant(),
            ["automatic_gain_control"] = actual.AutomaticGainControl.ToString().ToLowerInvariant(),
            ["suspended"] = session.IsSuspended,
        });
        return actual.AutomaticGainControl;
    }
}
