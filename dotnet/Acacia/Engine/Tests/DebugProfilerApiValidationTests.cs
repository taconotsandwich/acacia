using System.Numerics;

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
}
