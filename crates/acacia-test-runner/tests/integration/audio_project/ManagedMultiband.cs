using Acacia.Engine;
using Acacia.Engine.Audio;
using Acacia.Testing;

internal static class ManagedMultiband
{
    internal static void Check(TestContext test, AudioVoice background)
    {
        if (!background.IsValid)
            throw new InvalidOperationException("Multiband background voice was already invalid before the trial.");
        background.Pause();
        Audio.Render(256);
        try
        {
            // Keep the source alive through the voice and bus latency reads.
            var samples = new float[2048];
            samples[0] = 1f;
            samples[1] = -0.5f;
            using var clip = AudioClipAsset.Buffered(samples, channels: 2);
            foreach (bool bus in new[] { false, true })
            {
                float[] reference = Render(clip.Asset, bus, 0f);
                float[] delayed = Render(clip.Asset, bus, 5f);
                for (int i = 0; i < 480; i++) Expect.Equal(0f, delayed[i]);
                Expect.IsTrue(reference.Any(value => Math.Abs(value) > 0.01f));
                for (int i = 480; i < delayed.Length; i++)
                    Expect.Near(reference[i - 480], delayed[i], 0.00001);
            }
            foreach (bool compensated in new[] { false, true })
                foreach (bool bus in new[] { false, true }) ExternalDetector(test, bus, compensated);
            test.Observe("multiband_lookahead", new Dictionary<string, object?> {
                ["latency_frames"] = 240,
                ["voice_and_bus_match_delayed_program"] = true,
            });
        }
        finally { if (background.IsValid) background.Resume(); }
    }

    private static void ExternalDetector(TestContext test, bool onBus, bool compensated)
    {
        var signal = new float[8192];
        for (int frame = 0; frame < signal.Length / 2; frame++) {
            float value = MathF.Sin(frame * 0.17f);
            signal[frame * 2] = value;
            signal[frame * 2 + 1] = -value;
        }
        using var clip = AudioClipAsset.Buffered(signal, channels: 2);
        AudioBus programBus = AudioMixer.MusicBus;
        AudioVoice Play(AudioBusId bus, float volume) => Audio.Play(clip.Asset, new AudioPlayOptions {
            Bus = bus, Volume = volume, Looping = true,
            MixMatrix = new AudioChannelMixMatrix(2, 2, [1f, 0f, 0f, 1f]),
        });
        var program = Play(programBus.Id, 0.4f);
        var key = Play(AudioBusId.Sfx, 0.8f);
        AudioEffect? installed = null;
        int blockFrames = PreparedFrames(program, onBus ? programBus : null);
        ulong latency = (ulong)blockFrames + 48;
        uint previousBudget = AudioMixer.LatencyCompensation.BudgetFrames;
        try {
            AudioMixer.SetLatencyCompensation(compensated ? checked((uint)latency + 512u) : 0);
            List<AudioEffectParameter> parameters = [new((int)AudioMultibandDynamicsParam.LookaheadMs, 1f)];
            for (int band = 0; band < 3; band++) {
                parameters.Add(new(2 + band * 7, -24f));
                parameters.Add(new(3 + band * 7, 10f));
                parameters.Add(new(6 + band * 7, 0f));
                parameters.Add(new(7 + band * 7, 10f));
            }
            var preset = new AudioPreset { Effects = [new AudioEffectPreset(AudioEffectKind.MultibandDynamics) {
                Sidechain = AudioBusId.Sfx, Parameters = parameters,
            }] };
            if (onBus) programBus.ApplyPreset(preset); else program.ApplyPreset(preset);
            var effect = onBus ? programBus.GetEffect(0) : program.GetEffect(0);
            installed = effect;
            Expect.Equal<AudioBusId?>(AudioBusId.Sfx, effect.Sidechain);
            Audio.Render(4096);
            Expect.Equal(latency, effect.LatencyFrames);
            Expect.Equal(compensated ? AudioLatencyCompensationState.Active : AudioLatencyCompensationState.Disabled,
                AudioMixer.LatencyCompensation.State);
            double compressed = ProgramEnergy(programBus.Id);
            key.Volume = 0f;
            Audio.Render(4096);
            double silentKey = ProgramEnergy(programBus.Id);
            Expect.IsTrue(silentKey > 0.01 && compressed < silentKey * 0.1);
            var inspection = AudioInspection.Capture();
            var inspected = inspection.Buses.SelectMany(bus => bus.Effects)
                .Concat(inspection.Voices.SelectMany(voice => voice.Effects))
                .Single(value => value.Handle == effect);
            Expect.Equal<AudioBusId?>(AudioBusId.Sfx, inspected.Sidechain);
            effect.SetSidechain(null);
            Expect.IsTrue(effect.Sidechain is null);
            Audio.Render(256);
            Expect.Equal(48ul, effect.LatencyFrames);
            effect.SetSidechain(AudioBusId.Sfx);
            Audio.Render(256);
            Expect.Equal(latency, effect.LatencyFrames);
            bool rejected = false;
            try { effect.SetSidechain(new AudioBusId(uint.MaxValue)); }
            catch (InvalidOperationException) { rejected = true; }
            Expect.IsTrue(rejected);
            Expect.Equal<AudioBusId?>(AudioBusId.Sfx, effect.Sidechain);
            test.Observe("multiband_external_detector", new Dictionary<string, object?> {
                ["bus_effect"] = onBus, ["compensated"] = compensated, ["compressed_energy"] = compressed,
                ["silent_key_energy"] = silentKey, ["latency_frames"] = latency, ["prepared_block_frames"] = blockFrames,
                ["preset_route"] = true, ["live_route"] = true, ["inspection_route"] = true,
            });
        }
        finally {
            AudioMixer.SetLatencyCompensation(previousBudget);
            if (onBus || program.IsValid) installed?.Remove();
            if (program.IsValid) program.Stop();
            if (key.IsValid) key.Stop();
            Audio.Render(256);
        }
    }

    private static int PreparedFrames(AudioVoice voice, AudioBus? bus)
    {
        var counts = new ProcessorCounts();
        var (processor, _) = ProcessorFactory.Register("acceptance.sidechain.format", counts);
        try {
            AudioEffect probe = bus is { } target ? target.AddEffect(processor) : voice.AddEffect(processor);
            probe.Remove();
            Expect.IsTrue(counts.LastDspFrames > 0);
            Expect.Equal(0, counts.InvalidFormat);
            return counts.LastDspFrames;
        }
        finally { processor.Unregister(); }
    }

    private static double ProgramEnergy(AudioBusId bus)
    {
        using var pcm = AudioMixer.SubscribePcm(bus, new AudioPcmOptions { CapacityFrames = 1024 });
        Audio.Render(512);
        var samples = new float[1024];
        int frames = 0;
        while (frames < 512) {
            int count = pcm.Read(samples.AsSpan(frames * 2)).Frames;
            Expect.IsTrue(count > 0);
            frames += count;
        }
        return samples.Sum(value => (double)value * value);
    }

    private static float[] Render(AudioClipAsset clip, bool bus, float milliseconds)
    {
        var voice = Audio.Play(clip, new AudioPlayOptions {
            MixMatrix = new AudioChannelMixMatrix(2, 2, [1f, 0f, 0f, 1f]),
        });
        AudioEffect? effect = null;
        string stage = "create effect";
        try
        {
            effect = bus ? AudioMixer.MasterBus.AddEffect(AudioEffectKind.MultibandDynamics)
                : voice.AddEffect(AudioEffectKind.MultibandDynamics);
            stage = "set lookahead";
            int parameter = (int)AudioMultibandDynamicsParam.LookaheadMs;
            effect.Value.SetParameter(parameter, milliseconds);
            Expect.Near(milliseconds, effect.Value.GetParameter(parameter), 0.00001);
            stage = "render impulse";
            float[] rendered = Audio.Render(768);
            stage = "read effect latency";
            Expect.Equal((ulong)(milliseconds * 48), effect.Value.LatencyFrames);
            stage = "read voice latency";
            if (!bus) Expect.Equal((ulong)(milliseconds * 48), voice.EffectLatencyFrames);
            return rendered;
        }
        catch (Exception error)
        {
            throw new InvalidOperationException($"Multiband bus={bus} lookahead={milliseconds} stage={stage} voice={voice.Id} state={voice.State}: {error.Message}", error);
        }
        finally
        {
            if (bus || voice.IsValid) effect?.Remove();
            if (voice.IsValid) voice.Stop();
            Audio.Render(256);
        }
    }
}
