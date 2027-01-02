using Acacia.Engine;
using Acacia.Testing;
using System.Numerics;
using Acacia.Engine.Audio;

internal static class ManagedProcessors
{
    private const int Cycles = 8;

    internal static async Task Check(TestContext test, AudioVoice source)
    {
        using var snapshotHandle = Assets.Load(Assets.Resolve<AudioSnapshotAsset>(
            "project://assets/audio/managed_processor.acaciadata"));
        AudioSnapshotAsset snapshot = await snapshotHandle.Ready;
        var dsp = new ProcessorCounts();
        var spatial = new ProcessorCounts();
        ulong[] registrations = AudioProcessors.List().Select(item => item.Id).Order().ToArray();
        for (int cycle = 0; cycle < Cycles; cycle++) {
            await Dsp(test, source, dsp, cycle, snapshot);
            await Spatializer(test, source, spatial);
        }
        await Graph(test, source);
        Collect();
        Expect.SequenceEqual(registrations, AudioProcessors.List().Select(item => item.Id).Order().ToArray());
        CheckCounts(dsp, Cycles * 2);
        CheckCounts(spatial, Cycles * Audio.MaxListeners);
        Expect.IsTrue(spatial.DirectionCalls > 0);
        test.Observe("managed_processors", new Dictionary<string, object?> {
            ["cycles"] = Cycles, ["dsp_instances"] = dsp.Created,
            ["spatializer_instances"] = spatial.Created,
            ["spatializer_instances_per_voice"] = Audio.MaxListeners,
            ["disposed_instances"] = dsp.Disposed + spatial.Disposed,
            ["dsp_callbacks"] = dsp.ProcessCalls, ["spatializer_callbacks"] = spatial.ProcessCalls,
            ["callback_allocated_bytes"] = dsp.CallbackAllocatedBytes + spatial.CallbackAllocatedBytes,
            ["disposed_while_processing"] = dsp.DisposedWhileProcessing + spatial.DisposedWhileProcessing,
            ["reclamation_mode"] = "manual",
            ["factory_roots_released"] = true, ["instance_roots_released"] = true,
            ["failed_registration_releases_factory"] = true,
            ["typed_parameters_verified"] = true, ["bypass_verified"] = true,
            ["typed_presets_verified"] = true,
            ["typed_graph_verified"] = true,
            ["snapshot_overrides_verified"] = true,
            ["unregister_preserves_instances"] = true, ["callback_exception_contained"] = true,
        });
    }

    private static async Task Graph(TestContext test, AudioVoice source)
    {
        const string name = "managed-acceptance-graph-gain";
        var counts = new ProcessorCounts { MinimumDspFrames = 1 };
        var (processor, root) = ProcessorFactory.Register(name, counts);
        bool registered = true;
        AudioSourceGraph? program = null;
        AudioVoice? voice = null;
        using var clip = RuntimeAudioClip.Buffered(new float[] { 0.125f, -0.25f }, channels: 2);
        source.Pause();
        try {
            byte[] payload = [2];
            var definition = new AudioSourceGraphDefinition()
                .Node(1, AudioSourceGraphNode.Clip("input", 2, looping: true))
                .Node(2, AudioSourceGraphNode.Effect(new AudioEffectPreset(name) {
                    Parameters = [new(3, new AudioEffectParameterValue.Data(payload))],
                }, 2))
                .Node(3, AudioSourceGraphNode.Constant(new AudioGraphValue.Float(0.5f)))
                .Node(4, AudioSourceGraphNode.Constant(new AudioGraphValue.Integer(3)))
                .Node(5, AudioSourceGraphNode.Constant(new AudioGraphValue.Boolean(true)))
                .Connect(new(1, "audio"), new(2, "audio"))
                .Connect(new(3, "out"), new(2, "param_0"))
                .Connect(new(4, "out"), new(2, "param_1"))
                .Connect(new(5, "out"), new(2, "param_2"))
                .Output("audio", new(2, "audio"));
            program = definition.Prepare(48_000,
                new AudioSourceGraphOptions { TailSeconds = 0 },
                new Dictionary<string, AudioClipAsset> { ["input"] = clip.Asset });
            payload[0] = 0;
            Expect.Equal(0, counts.Created);
            processor.Unregister();
            registered = false;
            Collect();
            Expect.IsTrue(root.IsAlive);
            voice = Audio.Play(program);
            program.Dispose();
            program = null;
            float panGain = MathF.Sqrt(0.5f);
            RenderSignal(0.375f * panGain, -0.75f * panGain);
            Collect();
            Expect.IsTrue(root.IsAlive);
        }
        finally {
            voice?.Stop();
            program?.Dispose();
            if (registered) processor.Unregister();
            Render(new float[512]);
            await test.Wait.Frames(2);
            source.Resume();
        }
        Collect();
        Expect.IsFalse(root.IsAlive);
        CheckCounts(counts, 1);
    }

    private static async Task Dsp(TestContext test, AudioVoice source, ProcessorCounts counts, int cycle, AudioSnapshotAsset snapshot)
    {
        const string name = "managed-acceptance-gain";
        var (processor, root) = ProcessorFactory.Register(name, counts);
        AudioEffect? bus = null;
        AudioEffect? voice = null;
        bool registered = true;
        try {
            Collect();
            Expect.IsTrue(root.IsAlive);
            Expect.Equal(name, processor.Name);
            Expect.Equal<AudioProcessor?>(processor, AudioProcessors.Find(name));
            Expect.Equal(new AudioProcessorStatus(AudioProcessorKind.Effect, 0, 0, 4), processor.Status);
            WeakReference rejected = ProcessorFactory.RejectDuplicate(name, counts);
            Collect();
            Expect.IsFalse(rejected.IsAlive);
            Expect.Equal(
                new AudioEffectParameterInfo("steps", new AudioEffectParameterShape.Integer(1, 4, 1)),
                processor.GetParameterInfo(1));
            if (cycle % 2 == 0) {
                byte[] payload = [1];
                var preset = new AudioPreset {
                    Effects = [new AudioEffectPreset(name) {
                        Parameters = [new(0, 1f), new(1, 1), new(2, true),
                            new(3, new AudioEffectParameterValue.Data(payload))],
                    }],
                };
                AudioMixer.MasterBus.ApplyPreset(preset);
                source.ApplyPreset(preset);
                payload[0] = 0;
                bus = AudioMixer.MasterBus.GetEffect(0);
                voice = source.GetEffect(0);
            }
            else {
                bus = AudioMixer.MasterBus.AddEffect(processor);
                voice = source.AddEffect(processor);
            }
            Expect.Equal(2ul, processor.Status.LiveInstances);
            RenderSignal(0.125f, -0.25f);
            Configure(bus.Value, 0.5f, 3, 2);
            Configure(voice.Value, 0.25f, 2, 2);
            RenderSignal(0.375f, -0.75f);
            Expect.Equal(0ul, bus.Value.LatencyFrames);
            Expect.Equal(0ul, voice.Value.LatencyFrames);
            bool wrongType = false;
            try { bus.Value.SetIntegerParameter(bus.Value.Parameters[0], 2); }
            catch (InvalidOperationException) { wrongType = true; }
            Expect.IsTrue(wrongType);
            RenderSignal(0.375f, -0.75f);
            bus.Value.SetBooleanParameter(bus.Value.Parameters[2], false);
            RenderSignal(0, 0);
            AudioEffect busEffect = bus.Value;
            busEffect.Bypass = true;
            RenderSignal(0.125f, -0.25f);
            busEffect.Bypass = false;
            bus.Value.SetBooleanParameter(bus.Value.Parameters[2], true);
            RenderSignal(0.375f, -0.75f);
            if (cycle == 0) {
                await Snapshot(test, snapshot, bus.Value);
                Pressure(test);
            }
            if (cycle == Cycles - 1) {
                counts.Fail = true;
                RenderSignal(0, 0);
                Expect.Equal(2ul, processor.Status.FaultCount);
                RenderSignal(0, 0);
                Expect.Equal(2ul, processor.Status.FaultCount);
            }
            processor.Unregister();
            registered = false;
            Expect.IsTrue(AudioProcessors.Find(name) is null);
            Collect();
            Expect.IsTrue(root.IsAlive);
            RenderSignal(counts.Fail ? 0 : 0.375f, counts.Fail ? 0 : -0.75f);
        }
        finally {
            bus?.Remove();
            voice?.Remove();
            if (registered) processor.Unregister();
            counts.Fail = false;
            RenderSignal(0.125f, -0.25f);
            await test.Wait.Frames(2);
        }
        Collect();
        Expect.IsFalse(root.IsAlive);
        Expect.Equal((cycle + 1) * 2, counts.Disposed);
    }

    private static async Task Spatializer(TestContext test, AudioVoice source, ProcessorCounts counts)
    {
        const string name = "managed-acceptance-direction";
        var (processor, root) = ProcessorFactory.Register(name, counts, true);
        AudioVoice? voice = null;
        bool registered = true;
        using var clip = RuntimeAudioClip.Buffered(new float[] { 0.25f, 0.25f }, channels: 1);
        source.Pause();
        try {
            Collect();
            Expect.IsTrue(root.IsAlive);
            Expect.Equal(new AudioProcessorStatus(AudioProcessorKind.Spatializer, 0, 0, 0), processor.Status);
            voice = Audio.Play(clip.Asset, new AudioPlayOptions {
                Looping = true, Spatializer = new AudioSpatializer(name),
                Attenuation = new AudioAttenuation { MinDistance = 10, MaxDistance = 100 },
                Placement = AudioPlacement.At3D(new Vector3(0, 0, 1)),
            });
            RenderSignal(0.2f, -0.1f);
            voice.Value.SetPlacement(AudioPlacement.At3D(new Vector3(0, 0, -1)));
            RenderSignal(0.3f, -0.1f);
            voice.Value.SetPlacement(AudioPlacement.At3D(new Vector3(1, 0, 0)));
            RenderSignal(0.25f, -0.1f);
            Expect.Equal((ulong)Audio.MaxListeners, processor.Status.LiveInstances);
            Expect.Equal(0ul, processor.Status.FaultCount);
            processor.Unregister();
            registered = false;
            Collect();
            Expect.IsTrue(root.IsAlive);
            RenderSignal(0.25f, -0.1f);
        }
        finally {
            voice?.Stop();
            if (registered) processor.Unregister();
            Render(new float[512]);
            await test.Wait.Frames(2);
            source.Resume();
        }
        Collect();
        Expect.IsFalse(root.IsAlive);
    }

    private static async Task Snapshot(TestContext test, AudioSnapshotAsset snapshot, AudioEffect effect)
    {
        Expect.Equal(0u, effect.RequireHandle().Slot);
        AudioMixer.ActivateSnapshot(snapshot, AudioFade.Immediate);
        try {
            // The continuation pump precedes LateUpdate's snapshot evaluation.
            // Cross a complete update before inspecting rendered overrides.
            await test.Wait.Frames(2);
            Expect.IsTrue(AudioMixer.IsSnapshotActive(snapshot.Name));
            RenderSignal(0.1875f, -0.375f);
            effect.SetParameter(effect.Parameters[0], 0.125f);
            RenderSignal(0.1875f, -0.375f);
            effect.Bypass = true;
            RenderSignal(0.125f, -0.25f);
            effect.Bypass = false;
            RenderSignal(0.1875f, -0.375f);
        }
        finally {
            AudioMixer.DeactivateSnapshot(snapshot.Name, AudioFade.Immediate);
            await test.Wait.Frames(2);
        }
        Expect.IsFalse(AudioMixer.IsSnapshotActive(snapshot.Name));
        Expect.Equal(0.125f, effect.GetParameter(effect.Parameters[0]));
        RenderSignal(0.09375f, -0.1875f);
        effect.SetParameter(effect.Parameters[0], 0.5f);
        RenderSignal(0.375f, -0.75f);
    }

    private static void Configure(AudioEffect effect, float gain, int steps, byte factor)
    {
        byte[] data = [factor];
        effect.SetParameter(effect.Parameters[0], gain);
        effect.SetIntegerParameter(effect.Parameters[1], steps);
        effect.SetBooleanParameter(effect.Parameters[2], true);
        effect.SetDataParameter(effect.Parameters[3], data);
        data[0] = 0;
        Expect.Equal(gain, effect.GetParameter(effect.Parameters[0]));
        Expect.Equal(steps, effect.GetIntegerParameter(effect.Parameters[1]));
        Expect.IsTrue(effect.GetBooleanParameter(effect.Parameters[2]));
        Expect.SequenceEqual(new byte[] { factor }, effect.GetDataParameter(effect.Parameters[3]));
    }

    private static void Pressure(TestContext test)
    {
        float[] samples = new float[1024];
        for (int block = 0; block < 32; block++) Render(samples);
        using var ready = new ManualResetEventSlim();
        using var start = new ManualResetEventSlim();
        int stop = 0;
        long allocated = 0;
        int collections = 0;
        var pressure = new Thread(() => {
            ready.Set();
            start.Wait();
            for (int batch = 0; batch < 256 && Volatile.Read(ref stop) == 0; batch++) {
                byte[] bytes = new byte[65_536];
                bytes[0] = 1;
                Interlocked.Add(ref allocated, bytes.Length);
                GC.KeepAlive(bytes);
                if ((allocated & ((1 << 20) - 1)) == 0) {
                    GC.Collect(2, GCCollectionMode.Forced, blocking: true, compacting: true);
                    Interlocked.Increment(ref collections);
                }
                Thread.Yield();
            }
        }) { IsBackground = true, Name = "Acacia audio acceptance GC pressure" };
        pressure.Start();
        ready.Wait();
        const int blocks = 1024;
        try {
            start.Set();
            for (int block = 0; block < blocks; block++) {
                Render(samples);
                Signal(samples, 0.375f, -0.75f);
            }
        }
        finally {
            Volatile.Write(ref stop, 1);
            pressure.Join();
        }
        Expect.IsTrue(allocated > 0 && allocated <= 16 * 1024 * 1024 && collections > 0);
        test.Observe("managed_processor_gc_pressure", new Dictionary<string, object?> {
            ["blocks"] = blocks, ["frames_per_block"] = 512,
            ["allocated_bytes"] = allocated, ["forced_collections"] = collections,
            ["allocation_limit_bytes"] = 16 * 1024 * 1024,
            ["mode"] = "manual", ["realtime_guarantee"] = false,
        });
    }

    private static void CheckCounts(ProcessorCounts counts, int created)
    {
        Expect.Equal(created, counts.Created);
        Expect.Equal(created, counts.Disposed);
        Expect.Equal(0, counts.InvalidFormat);
        Expect.Equal(0, counts.DisposedWhileProcessing);
        Expect.Equal(0L, counts.CallbackAllocatedBytes);
        Expect.IsTrue(counts.ProcessCalls > 0);
        foreach (WeakReference instance in counts.Instances) Expect.IsFalse(instance.IsAlive);
    }

    private static void Collect() { GC.Collect(); GC.WaitForPendingFinalizers(); GC.Collect(); }

    private static void Render(Span<float> samples)
    {
        Audio.Render(samples);
    }

    private static void RenderSignal(float left, float right)
    {
        Span<float> samples = stackalloc float[514];
        Render(samples);
        Signal(samples, left, right);
    }

    private static void Signal(ReadOnlySpan<float> samples, float left, float right)
    {
        for (int index = 0; index < samples.Length; index++)
            Expect.Near(index % 2 == 0 ? left : right, samples[index], 0.00001);
    }
}
