using System.Numerics;
using Acacia.Engine.Mathematics;

using Xunit;

namespace Acacia.Engine.Tests;

public class DebugProfilerApiValidationTests
{
    [Fact]
    public void Color_RejectsInvalidComponents()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => new Color(-0.01f, 0f, 0f));
        Assert.Throws<ArgumentOutOfRangeException>(() => new Color(0f, 0f, 0f, float.NaN));
        Assert.Equal(Color.White, new Color(1f, 1f, 1f, 1f));
    }

    [Fact]
    public void DebugLog_RejectsInvalidCategoryAndLineBeforeNativeCall()
    {
        Assert.Throws<ArgumentException>(() => Debug.LogError("message", ""));
        Assert.Throws<ArgumentNullException>(() => Debug.LogError("message", null!));
        Assert.Throws<ArgumentOutOfRangeException>(() => Debug.LogError("message", "General", line: -1));
    }

    [Fact]
    public void DebugDraw_RejectsInvalidValuesBeforeNativeCall()
    {
        Assert.Throws<ArgumentOutOfRangeException>(
            () => Debug.DrawLine(new Vector3(float.NaN, 0f, 0f), Vector3.One, Color.White));
        Assert.Throws<ArgumentOutOfRangeException>(
            () => Debug.DrawLine(Vector3.Zero, Vector3.One, Color.White, duration: -0.01f));
        Assert.Throws<ArgumentOutOfRangeException>(
            () => Debug.DrawRay(Vector3.Zero, new Vector3(0f, float.PositiveInfinity, 0f), Color.White));
    }

    [Fact]
    public void Profiler_RejectsInvalidScopeNamesBeforeNativeCall()
    {
        Assert.Throws<ArgumentNullException>(() => Profiler.BeginScope(null!));
        Assert.Throws<ArgumentException>(() => Profiler.BeginScope(""));
        Assert.Throws<ArgumentException>(() => new ProfilerScope(" "));
    }

    [Fact]
    public void FfiMetrics_AreExplicitlyEnabledAndResettable()
    {
        Profiler.FfiMetricsEnabled = false;
        Profiler.ResetFfiMetrics();

        FfiCallProfiler.Record("Transform", FfiCallMode.SnapshotRead, "disabled_call", FfiCallProfiler.GetTimestamp());
        Assert.Empty(Profiler.CaptureFfiMetrics());

        Profiler.FfiMetricsEnabled = true;
        long start = FfiCallProfiler.GetTimestamp();
        FfiCallProfiler.Record("Transform", FfiCallMode.SnapshotRead, "acacia_entity_get_transform_3d", start);
        FfiCallProfiler.Record("Transform", FfiCallMode.SnapshotRead, "acacia_entity_get_transform_3d", start);

        var metrics = Profiler.CaptureFfiMetrics();
        var metric = Assert.Single(metrics);
        Assert.Equal("Transform", metric.Group);
        Assert.Equal(FfiCallMode.SnapshotRead, metric.Mode);
        Assert.Equal("acacia_entity_get_transform_3d", metric.Name);
        Assert.Equal(2UL, metric.Count);

        Assert.Single(Profiler.CaptureFfiMetrics(reset: true));
        Assert.Empty(Profiler.CaptureFfiMetrics());
        Profiler.FfiMetricsEnabled = false;
    }
}
