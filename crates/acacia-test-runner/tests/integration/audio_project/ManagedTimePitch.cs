using Acacia.Engine;
using Acacia.Engine.Audio;
using Acacia.Testing;

internal static class ManagedTimePitch
{
    private const int Rate = 48_000;
    private const int Frames = 8192;

    public static void Check(TestContext test, AudioVoice baseline)
    {
        baseline.Pause();
        Audio.Render(256);
        try { Qualify(test); }
        finally { baseline.Resume(); Audio.Render(256); }
    }

    private static void Qualify(TestContext test)
    {
        float[] samples = new float[Rate * 4];
        for (int frame = 0; frame < Rate * 2; frame++) {
            float value = (float)Math.Sin(Math.Tau * 220 * frame / Rate) * 0.25f;
            samples[frame * 2] = value;
            samples[frame * 2 + 1] = value * -0.4f;
        }
        using var clip = RuntimeAudioClip.Buffered(samples);
        var lookaheads = new List<uint>();
        foreach (AudioTimeStretchQuality quality in new[] {
            AudioTimeStretchQuality.LowLatency, AudioTimeStretchQuality.Balanced, AudioTimeStretchQuality.HighQuality,
        }) {
            AudioVoice voice = Audio.Play(clip.Asset, Options(new(0.75f, 12, quality)));
            try {
                uint lookahead = voice.TimeStretchLookaheadFrames;
                Expect.IsTrue(lookahead > 0);
                if (lookaheads.Count > 0) Expect.IsTrue(lookahead > lookaheads[^1]);
                lookaheads.Add(lookahead);
                Audio.Render(16384);
                Measure(voice, 0.75, 440);
                voice.Tempo = 1.5f;
                voice.TransposeSemitones = -12;
                Expect.Equal(new AudioTimeStretchOptions(1.5f, -12, quality), voice.TimeStretch);
                Expect.Equal(lookahead, voice.TimeStretchLookaheadFrames);
                Audio.Render(16384);
                Measure(voice, 1.5, 110);
            }
            finally { voice.Stop(); Audio.Render(256); }
        }
        AudioVoice effectVoice = Audio.Play(clip.Asset, Options(new()));
        try {
            AudioEffect effect = effectVoice.AddEffect(AudioEffectKind.PitchShift);
            effect.SetParameter(AudioPitchShiftParam.Semitones, 12);
            effect.SetParameter(AudioPitchShiftParam.Mix, 1);
            int latency = checked((int)effect.LatencyFrames);
            Expect.IsTrue(latency > 0);
            Audio.Render(latency + 16384);
            Measure(effectVoice, 1, 440);
            effect.SetParameter(AudioPitchShiftParam.Semitones, -12);
            Audio.Render(latency + 16384);
            Measure(effectVoice, 1, 110);
            effect.Remove();
            Audio.Render(16384);
            Measure(effectVoice, 1, 220);
        }
        finally { effectVoice.Stop(); Audio.Render(256); }
        test.Observe("time_pitch", new Dictionary<string, object?> {
            ["qualities"] = 3, ["lookahead_frames"] = lookaheads,
            ["tempo_and_pitch_independent"] = true, ["live_controls_rendered"] = true,
            ["stereo_balance_preserved"] = true, ["effect_pitch_and_removal_rendered"] = true,
        });
    }

    private static AudioPlayOptions Options(AudioTimeStretchOptions stretch) => new() {
        Looping = true, TimeStretch = stretch,
        MixMatrix = new AudioChannelMixMatrix(2, 2, [1f, 0f, 0f, 1f]),
    };

    private static void Measure(AudioVoice voice, double tempo, double frequency)
    {
        using AudioVoiceMonitor monitor = voice.GetMonitor();
        double before = monitor.PlayedSeconds;
        double start = Audio.DspTime;
        float[] samples = Audio.Render(Frames);
        Expect.Near(start + (double)Frames / Rate, Audio.DspTime, 1e-12);
        double delta = (monitor.PlayedSeconds - before + 2) % 2;
        Expect.Near(Frames * tempo, delta * Rate, 1);
        double real = 0, imaginary = 0;
        for (int frame = 0; frame < Frames; frame++) {
            float left = samples[frame * 2], right = samples[frame * 2 + 1];
            Expect.IsTrue(float.IsFinite(left) && float.IsFinite(right));
            Expect.Near(left * -0.4, right, 0.001);
            double phase = Math.Tau * frequency * frame / Rate;
            real += left * Math.Cos(phase);
            imaginary += left * Math.Sin(phase);
        }
        Expect.Near(0.25, 2 * Math.Sqrt(real * real + imaginary * imaginary) / Frames, 0.0625);
    }
}
