using System.Reflection;
using System.Text.Json;
using Xunit;

namespace Acacia.Testing.Tests;

[Collection("Engine event loop")]
public sealed class MeasureTests
{
    [Fact]
    public void MeasureOptionsDefaultsAndValidation()
    {
        var defaults = new MeasureOptions();
        Assert.Equal(10, defaults.WarmupFrames);
        Assert.Equal(60, defaults.SampleFrames);
        defaults.Validate();

        Assert.Throws<ArgumentOutOfRangeException>(() => new MeasureOptions { WarmupFrames = -1 }.Validate());
        Assert.Throws<ArgumentOutOfRangeException>(() => new MeasureOptions { SampleFrames = 0 }.Validate());
    }

    [Fact]
    public void MeasureBudgetValidationAndFailureMessagesNameMeasuredLimitAndFrames()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new MeasureBudget { MaxMedianFrameMs = double.NaN }.Check(SampleMeasurement())
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new MeasureBudget { MaxP95FrameMs = -0.1 }.Check(SampleMeasurement())
        );

        Measurement sample = SampleMeasurement();
        new MeasureBudget
        {
            MaxMedianFrameMs = 9.0,
            MaxP95FrameMs = 15.0,
            MaxAllocationsPerFrame = 3,
            MaxAllocatedBytesPerFrame = 512,
            MaxPeakRssGrowthBytes = 64UL * 1024 * 1024,
            MaxManagedAllocatedBytesPerFrame = 1024,
        }.Check(sample);

        (MeasureBudget Budget, string Measured, string Limit)[] failingCases =
        [
            (new MeasureBudget { MaxMedianFrameMs = 8.0 }, "8.500", "8.000"),
            (new MeasureBudget { MaxP95FrameMs = 12.0 }, "14.200", "12.000"),
            (new MeasureBudget { MaxAllocationsPerFrame = 2 }, "3", "2"),
            (new MeasureBudget { MaxAllocatedBytesPerFrame = 256 }, "512", "256"),
            (new MeasureBudget { MaxPeakRssGrowthBytes = 32UL * 1024 * 1024 }, "67108864", "33554432"),
            (new MeasureBudget { MaxManagedAllocatedBytesPerFrame = 512 }, "1024", "512"),
        ];
        foreach ((MeasureBudget budget, string measured, string limit) in failingCases)
        {
            TestFailure failure = Assert.Throws<TestFailure>(() => budget.Check(sample));
            Assert.Contains("combat.frame", failure.Message);
            Assert.Contains(measured, failure.Message);
            Assert.Contains(limit, failure.Message);
            Assert.Contains("20 frames", failure.Message);
            Assert.NotNull(failure.Expected);
            Assert.NotNull(failure.Actual);
        }
    }

    [Fact]
    public void MeasureFramesExcludesWarmupFromManagedAllocationsAndEmitsProtocolCommands()
    {
        Type scheduler = typeof(Engine.Acacia).Assembly.GetType("Acacia.Engine.ContinuationScheduler")!;
        Action tick = scheduler
            .GetMethod("Tick", BindingFlags.NonPublic | BindingFlags.Static)!
            .CreateDelegate<Action>();
        Action clear = scheduler
            .GetMethod("Clear", BindingFlags.NonPublic | BindingFlags.Static)!
            .CreateDelegate<Action>();
        clear();
        try
        {
            TestContext context = TestExecutionTests.Context();
            var options = new MeasureOptions { WarmupFrames = 2, SampleFrames = 3 };
            var budget = new MeasureBudget { MaxManagedAllocatedBytesPerFrame = 16384, MaxAllocationsPerFrame = 4 };
            var execution = new TestExecution(
                TestExecutionTests.Definition(() =>
                    new TestInvocation(async ctx => await Measure.Frames(ctx, "combat.frame", options, budget), [], [])
                ),
                context
            );
            execution.Start();
            JsonElement begin = Assert.Single(context.DrainCommands());
            Assert.Equal("begin_measure", begin.GetProperty("op").GetString());
            Assert.Equal("combat.frame", begin.GetProperty("name").GetString());
            Assert.Equal(2U, begin.GetProperty("options").GetProperty("warmup_frames").GetUInt32());
            Assert.Equal(3U, begin.GetProperty("options").GetProperty("sample_frames").GetUInt32());
            Assert.Equal(
                16384UL,
                begin.GetProperty("budget").GetProperty("max_managed_allocated_bytes_per_frame").GetUInt64()
            );

            // Warm-up frames allocate large managed buffers that must not enter the sample delta.
            byte[] warmupTrash1 = new byte[256 * 1024];
            Assert.Equal(256 * 1024, warmupTrash1.Length);
            tick();
            byte[] warmupTrash2 = new byte[256 * 1024];
            Assert.Equal(256 * 1024, warmupTrash2.Length);
            tick();
            Assert.Empty(context.DrainCommands());

            // Sample frames allocate exact known buffers on the owning thread.
            byte[] sampleChunk1 = new byte[4096];
            Assert.Equal(4096, sampleChunk1.Length);
            tick();
            byte[] sampleChunk2 = new byte[4096];
            Assert.Equal(4096, sampleChunk2.Length);
            tick();
            byte[] sampleChunk3 = new byte[4096];
            Assert.Equal(4096, sampleChunk3.Length);
            tick();

            Assert.Equal("passed", execution.Status);
            JsonElement end = Assert.Single(context.DrainCommands());
            Assert.Equal("end_measure", end.GetProperty("op").GetString());
            Assert.Equal("combat.frame", end.GetProperty("name").GetString());
            ulong managedBytes = end.GetProperty("managed_allocated_bytes").GetUInt64();
            Assert.InRange(managedBytes, 3UL * 4096, 128UL * 1024);
        }
        finally
        {
            clear();
        }
    }

    [Fact]
    public void MeasureRunUsesFakeClockReadsRssOnceAndCountsManagedAllocations()
    {
        double[] fakeMs = [10.0, 2.0, 6.0, 4.0];
        int index = 0;
        int rssReads = 0;
        var retained = new List<byte[]>(4);
        ulong[] rssMarks = [16_000_000UL, 16_777_216UL];
        Measurement measurement = Measure.RunWithProbes(
            "inline.work",
            4,
            () => retained.Add(new byte[2048]),
            () =>
            {
                double elapsed = fakeMs[index++];
                return () => elapsed;
            },
            GC.GetAllocatedBytesForCurrentThread,
            () => rssMarks[rssReads++]
        );

        Assert.Equal(4, retained.Count);
        Assert.Equal(2, rssReads);
        Assert.Equal("inline.work", measurement.Name);
        Assert.Equal(4, measurement.SampleFrames);
        Assert.Equal(2.0, measurement.MinFrameMs);
        Assert.Equal(5.0, measurement.MedianFrameMs);
        Assert.Equal(10.0, measurement.P95FrameMs);
        Assert.Equal(10.0, measurement.MaxFrameMs);
        Assert.Null(measurement.AllocationsPerFrame);
        Assert.Null(measurement.AllocatedBytesPerFrame);
        Assert.Equal(777_216UL, measurement.PeakRssGrowthBytes);
        Assert.NotNull(measurement.ManagedAllocatedBytesPerFrame);
        Assert.True(measurement.ManagedAllocatedBytesPerFrame >= 2048UL);
    }

    [Fact]
    public void MeasureRunFailsNativeAllocationBudgetBecauseNativeAllocationsAreNotMeasured()
    {
        Measurement measurement = Measure.Run("inline.unmeasured", 2, () => { });
        TestFailure allocFailure = Assert.Throws<TestFailure>(() =>
            new MeasureBudget { MaxAllocationsPerFrame = 0 }.Check(measurement)
        );
        Assert.Contains("not measured", allocFailure.Message);
        TestFailure bytesFailure = Assert.Throws<TestFailure>(() =>
            new MeasureBudget { MaxAllocatedBytesPerFrame = 0 }.Check(measurement)
        );
        Assert.Contains("not measured", bytesFailure.Message);
    }

    [Fact]
    public void TestContextHasNoPublicMeasureMethods()
    {
        MethodInfo[] publicMeasureMethods = typeof(TestContext)
            .GetMethods(BindingFlags.Public | BindingFlags.Instance | BindingFlags.Static)
            .Where(method => method.Name.Contains("Measure", StringComparison.OrdinalIgnoreCase))
            .ToArray();
        Assert.Empty(publicMeasureMethods);
    }

    private static Measurement SampleMeasurement() =>
        new()
        {
            Name = "combat.frame",
            SampleFrames = 20,
            MedianFrameMs = 8.5,
            P95FrameMs = 14.2,
            MinFrameMs = 5.0,
            MaxFrameMs = 16.0,
            AllocationsPerFrame = 3,
            AllocatedBytesPerFrame = 512,
            PeakRssGrowthBytes = 64UL * 1024 * 1024,
            ManagedAllocatedBytesPerFrame = 1024,
        };
}
