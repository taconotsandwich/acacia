using System.Diagnostics;
using System.Numerics;
using System.Runtime.InteropServices;
using Acacia.Engine.Curves;
using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class TweenAllocationTests(ITestOutputHelper output)
{
    [Fact]
    public void MeasurePlaybackCostsWhenExplicitlyRequested()
    {
        if (System.Environment.GetEnvironmentVariable("ACACIA_TWEEN_PERF") != "1")
            return;
        MeasureConstruction();
        Assert.True(
            NativeFfiFixture.IsAvailable(
                "tween performance",
                "acacia_tween_definition_play",
                "acacia_test_world_install"
            )
        );
        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            var entity = new EntityRef(NativeMethods.acacia_node_create_with_dimension(2));
            foreach (int children in new[] { 1, 16, 128 })
            foreach (bool markers in new[] { false, true })
            foreach (bool cold in new[] { false, true })
            {
                var clip = TweenClip.Sequence();
                for (int i = 0; i < children; i++)
                {
                    clip = clip.Append(TweenClip.To(TweenTarget<Vector3>.Named("position"), Vector3.One, 1));
                    if (markers)
                        clip = clip.Append(TweenClip.Callback("marker"));
                }
                var bindings = new TweenBindings()
                    .BindTarget("position", TweenTargets.LocalPosition3D(entity))
                    .BindCallback("marker", static () => { });
                for (int i = 0; i < 128; i++)
                    Retire(clip.Play(bindings));
                var samples = new double[512];
                long allocated = 0;
                int gen0 = GC.CollectionCount(0),
                    gen1 = GC.CollectionCount(1),
                    gen2 = GC.CollectionCount(2);
                for (int i = 0; i < samples.Length; i++)
                {
                    var candidate = cold ? clip.With(clip.Settings) : clip;
                    long before = GC.GetAllocatedBytesForCurrentThread();
                    long start = Stopwatch.GetTimestamp();
                    var handle = candidate.Play(bindings);
                    samples[i] = Stopwatch.GetElapsedTime(start).TotalNanoseconds;
                    allocated += GC.GetAllocatedBytesForCurrentThread() - before;
                    Retire(handle);
                    if (cold)
                        candidate.Prepared.Dispose();
                }
                gen0 = GC.CollectionCount(0) - gen0;
                gen1 = GC.CollectionCount(1) - gen1;
                gen2 = GC.CollectionCount(2) - gen2;
                Array.Sort(samples);
                output.WriteLine(
                    System.Text.Json.JsonSerializer.Serialize(
                        new
                        {
                            @case = $"managed.play.{(cold ? "cold" : "warm")}.{children}.markers-{markers}",
                            samples = samples.Length,
                            p50_ns = samples[256],
                            p95_ns = samples[486],
                            p99_ns = samples[506],
                            managed_bytes = allocated / samples.Length,
                            gen0,
                            gen1,
                            gen2,
                            gc_scope = "whole measured loop including retirement",
                            native_allocations = "measured separately",
                        }
                    )
                );
            }
            var position = TweenTargets.LocalPosition3D(entity);
            var oneShotSamples = new double[512];
            long oneShotBytes = 0;
            for (int i = 0; i < oneShotSamples.Length; i++)
            {
                long before = GC.GetAllocatedBytesForCurrentThread();
                long start = Stopwatch.GetTimestamp();
                var handle = Tween.To(position, Vector3.One, 1);
                oneShotSamples[i] = Stopwatch.GetElapsedTime(start).TotalNanoseconds;
                oneShotBytes += GC.GetAllocatedBytesForCurrentThread() - before;
                Retire(handle);
            }
            Array.Sort(oneShotSamples);
            output.WriteLine(
                System.Text.Json.JsonSerializer.Serialize(
                    new
                    {
                        @case = "managed.play.oneshot.1",
                        samples = oneShotSamples.Length,
                        p50_ns = oneShotSamples[256],
                        p95_ns = oneShotSamples[486],
                        p99_ns = oneShotSamples[506],
                        managed_bytes = oneShotBytes / oneShotSamples.Length,
                    }
                )
            );
            var completed = TweenClip
                .Delay(1)
                .Append(TweenClip.Callback(static () => { }))
                .With(new() { Clock = TweenClock.Manual });
            var deliverySamples = new double[128];
            long deliveryBytes = 0;
            for (int sample = -16; sample < deliverySamples.Length; sample++)
            {
                for (int i = 0; i < 64; i++)
                    completed.Play();
                TweenPlugin.AdvanceManual(1);
                long before = GC.GetAllocatedBytesForCurrentThread();
                long start = Stopwatch.GetTimestamp();
                var report = TweenPlugin.DrainCallbacks();
                double elapsed = Stopwatch.GetElapsedTime(start).TotalNanoseconds;
                long bytes = GC.GetAllocatedBytesForCurrentThread() - before;
                Assert.Empty(report.Failures);
                Assert.Equal(64u, report.Invoked);
                if (sample >= 0)
                {
                    deliverySamples[sample] = elapsed;
                    deliveryBytes += bytes;
                }
            }
            Array.Sort(deliverySamples);
            output.WriteLine(
                System.Text.Json.JsonSerializer.Serialize(
                    new
                    {
                        @case = "managed.delivery.64",
                        samples = 128,
                        p50_ns = deliverySamples[64],
                        p95_ns = deliverySamples[121],
                        p99_ns = deliverySamples[126],
                        managed_bytes = deliveryBytes / 128,
                    }
                )
            );
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
        }
        finally
        {
            TweenPlugin.Reset();
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }

    [Fact]
    public void ReplayingPreparedDefinitionsAvoidsRepeatedGraphEncodingAllocations()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "prepared tween allocations",
                "acacia_tween_definition_play",
                "acacia_test_world_install"
            )
        )
            return;
        TweenCallbackRegistry.Clear();
        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            var entity = new EntityRef(NativeMethods.acacia_node_create_with_dimension(2));
            var clip = TweenClip.Sequence();
            for (int i = 0; i < 64; i++)
                clip = clip.Append(TweenClip.To(TweenTarget<Vector3>.Named("position"), Vector3.One * i, 1))
                    .Append(TweenClip.Callback("marker"));
            var bindings = new TweenBindings()
                .BindTarget("position", TweenTargets.LocalPosition3D(entity))
                .BindCallback("marker", () => { });
            for (int i = 0; i < 16; i++)
                Retire(clip.Play(bindings));
            (long bytes, double ns) Measure(bool fresh)
            {
                long bytes = 0,
                    ticks = 0;
                for (int i = 0; i < 64; i++)
                {
                    var candidate = fresh ? clip.With(clip.Settings) : clip;
                    long before = GC.GetAllocatedBytesForCurrentThread();
                    long start = Stopwatch.GetTimestamp();
                    var handle = candidate.Play(bindings);
                    ticks += Stopwatch.GetTimestamp() - start;
                    bytes += GC.GetAllocatedBytesForCurrentThread() - before;
                    Retire(handle);
                }
                return (bytes / 64, ticks * 1e9 / Stopwatch.Frequency / 64);
            }
            var cold = Measure(true);
            var warm = Measure(false);
            output.WriteLine(
                $"129-node Play: unprepared={cold.bytes} managed bytes/{cold.ns:F1} ns; prepared={warm.bytes} managed "
                    + $"bytes/{warm.ns:F1} ns. Playback still allocates."
            );
            Assert.True(warm.bytes < cold.bytes, $"Prepared={warm.bytes}; unprepared={cold.bytes}");
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
        }
        finally
        {
            TweenPlugin.Reset();
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }

    [Fact]
    public void OneLineTransformStartsAllocateNothing()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "one-line tween allocations",
                "acacia_tween_start",
                "acacia_test_world_install"
            )
        )
            return;
        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            var entity = new EntityRef(NativeMethods.acacia_node_create_with_dimension(2));
            var settings = new TweenSettings { Ease = Ease.OutQuad };
            for (int i = 0; i < 16; i++)
                Retire(Tween.Position(entity, Vector3.One, 1, settings));
            long bytes = 0;
            for (int i = 0; i < 64; i++)
            {
                long before = GC.GetAllocatedBytesForCurrentThread();
                var handle = Tween.Position(entity, Vector3.One, 1, settings);
                bytes += GC.GetAllocatedBytesForCurrentThread() - before;
                Assert.True(handle.IsActive);
                Retire(handle);
            }
            Assert.Equal(0, bytes);

            var curved = new TweenSettings { Ease = Ease.Back(EaseDirection.Out, 1.5f) };
            var viaClip = Tween.Position(entity, Vector3.One, 1, curved);
            Assert.True(viaClip.IsActive);
            Retire(viaClip);
        }
        finally
        {
            TweenPlugin.Reset();
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct Fader
    {
        public float Amount;
    }

    [Fact]
    public unsafe void OneLineFieldAndDelayStartsAllocateNothing()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "one-line tween allocations",
                "acacia_tween_start",
                "acacia_test_world_install"
            )
        )
            return;
        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            uint id = NativeTestFixtures.acacia_test_world_register_component((uint)sizeof(Fader), 4);
            Ecs.RegisterComponentTypeId<Fader>((UIntPtr)id);
            var entity = new EntityRef(NativeMethods.acacia_node_create_with_dimension(2));
            Fader fader = default;
            Assert.Equal(
                StatusCode.Ok,
                NativeMethods.acacia_entity_add_component(
                    entity.Inner,
                    new ComponentTypeId { Id = (UIntPtr)id },
                    (IntPtr)(&fader),
                    (UIntPtr)sizeof(Fader)
                )
            );
            var amount = TweenBinding<float>.Resolve(id, nameof(Fader.Amount));
            var settings = new TweenSettings { Ease = Ease.OutQuad };
            for (int i = 0; i < 16; i++)
            {
                Retire(Tween.Float(entity, amount, 1, 1, settings));
                Retire(Tween.Delay(1));
            }
            long bytes = 0;
            for (int i = 0; i < 64; i++)
            {
                long before = GC.GetAllocatedBytesForCurrentThread();
                var field = Tween.Float(entity, amount, 1, 1, settings);
                var delay = Tween.Delay(1);
                bytes += GC.GetAllocatedBytesForCurrentThread() - before;
                Assert.True(field.IsActive);
                Assert.True(delay.IsActive);
                Retire(field);
                Retire(delay);
            }
            Assert.Equal(0, bytes);

            var finished = Tween.Float(entity, amount, 5, 1, settings);
            finished.Complete();
            Assert.True(Ecs.TryReadData<Fader>(entity, out fader));
            Assert.Equal(5, fader.Amount);
            TweenPlugin.DrainCompletions();
            Assert.Throws<TweenException>(() => Tween.Float(entity, amount, float.NaN, 1, settings));
            Assert.Throws<TweenException>(() => Tween.Float(entity, default, 1, 1, settings));
            Assert.Throws<TweenException>(() => Tween.Delay(double.NaN));
        }
        finally
        {
            TweenPlugin.Reset();
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }

    private static void Retire(TweenHandle handle)
    {
        handle.Kill();
        TweenPlugin.DrainCompletions();
    }

    private void MeasureConstruction()
    {
        var child = TweenClip.Delay(0.01);
        foreach (int count in new[] { 64, 256, 1024 })
        foreach (bool builder in new[] { false, true })
        {
            var samples = new double[128];
            long allocated = 0;
            for (int sample = -16; sample < samples.Length; sample++)
            {
                long before = GC.GetAllocatedBytesForCurrentThread();
                long start = Stopwatch.GetTimestamp();
                TweenClip clip;
                if (builder)
                {
                    using var sequence = TweenSequence.Create();
                    for (int i = 0; i < count; i++)
                        sequence.Append(child);
                    clip = sequence.ToClip();
                }
                else
                {
                    clip = TweenClip.Sequence();
                    for (int i = 0; i < count; i++)
                        clip = clip.Append(child);
                }
                double elapsed = Stopwatch.GetElapsedTime(start).TotalNanoseconds;
                long bytes = GC.GetAllocatedBytesForCurrentThread() - before;
                GC.KeepAlive(clip);
                if (sample >= 0)
                {
                    samples[sample] = elapsed;
                    allocated += bytes;
                }
            }
            Array.Sort(samples);
            output.WriteLine(
                System.Text.Json.JsonSerializer.Serialize(
                    new
                    {
                        @case = $"managed.construct.{(builder ? "builder" : "clip")}.{count}",
                        samples = samples.Length,
                        p50_ns = samples[64],
                        p95_ns = samples[121],
                        p99_ns = samples[126],
                        managed_bytes = allocated / samples.Length,
                    }
                )
            );
        }
    }

    [Fact]
    public void RunningClipTicksAndRetainedSnapshotsCreateNoManagedGarbage()
    {
        if (!NativeFfiFixture.IsAvailable("tween allocations", "acacia_tween_clip_play", "acacia_test_world_install"))
            return;
        TweenCallbackRegistry.Clear();
        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            var entity = new EntityRef(NativeMethods.acacia_node_create_with_dimension(2));
            var handle = TweenClip
                .To(TweenTargets.LocalPosition3D(entity), Vector3.One, 10000)
                .Append(TweenClip.Delay(1))
                .With(new() { Clock = TweenClock.Manual })
                .Play();
            for (int i = 0; i < 256; i++)
            {
                TweenPlugin.Advance(0.001);
                _ = handle.GetSnapshot();
            }
            long before = GC.GetAllocatedBytesForCurrentThread();
            long start = Stopwatch.GetTimestamp();
            for (int i = 0; i < 1000; i++)
                TweenPlugin.Advance(0.001);
            double advanceNs = Stopwatch.GetElapsedTime(start).TotalNanoseconds / 1000;
            long advancementBytes = GC.GetAllocatedBytesForCurrentThread() - before;
            before = GC.GetAllocatedBytesForCurrentThread();
            start = Stopwatch.GetTimestamp();
            double elapsed = 0;
            for (int i = 0; i < 10000; i++)
                elapsed += handle.GetSnapshot()!.Value.Elapsed;
            double snapshotNs = Stopwatch.GetElapsedTime(start).TotalNanoseconds / 10000;
            long snapshotBytes = GC.GetAllocatedBytesForCurrentThread() - before;
            Assert.True(elapsed > 0);
            output.WriteLine(
                $"Managed bridge: advance={advanceNs:F1} ns/call, snapshot={snapshotNs:F1} ns/call; allocated bytes="
                    + $"{advancementBytes}/{snapshotBytes}"
            );
            Assert.Equal(0, advancementBytes);
            Assert.Equal(0, snapshotBytes);
        }
        finally
        {
            TweenPlugin.Reset();
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }
}
