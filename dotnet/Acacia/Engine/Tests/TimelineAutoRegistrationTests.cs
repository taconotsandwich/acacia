using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Verifies that the generated <c>GeneratedTrackBinders.Register</c> entry point installs
/// factories for every built-in track type. The <c>[ModuleInitializer]</c> attribute makes
/// this run automatically when the engine assembly loads; this test re-invokes the entry
/// point so it does not depend on test execution order (other tests call
/// <see cref="TimelineRegistry.Reset"/>).
/// </summary>
public class TimelineAutoRegistrationTests
{
    [Fact]
    public void Register_InstallsFactoriesForEveryBuiltinTrackType()
    {
        TimelineRegistry.Reset();
        // The ModuleInitializer ran once on assembly load; re-invoke explicitly so this test
        // is independent of which test ran before it.
        InvokeGeneratedRegister();

        foreach (var id in Enum.GetValues<BuiltinTrackTypeId>())
        {
            Assert.True(
                TimelineRegistry.IsRegistered(id.AsHandle()),
                $"{id} should be registered after GeneratedTrackBinders.Register()");
        }
    }

    [Fact]
    public void Register_FactoriesProduceFreshInstancesPerLookup()
    {
        TimelineRegistry.Reset();
        InvokeGeneratedRegister();

        var first = TimelineRegistry.TryCreate(BuiltinTrackTypeId.TransformPosition.AsHandle(), out var a);
        var second = TimelineRegistry.TryCreate(BuiltinTrackTypeId.TransformPosition.AsHandle(), out var b);
        Assert.True(first);
        Assert.True(second);
        Assert.NotNull(a);
        Assert.NotNull(b);
        Assert.NotSame(a, b);
    }

    /// <summary>
    /// Invoke the generated <c>GeneratedTrackBinders.Register</c> method via reflection so this
    /// test does not need <c>internal</c> visibility into the generated class.
    /// </summary>
    private static void InvokeGeneratedRegister()
    {
        var t = typeof(BuiltinTrackTypeId).Assembly.GetType("Acacia.Engine.Timeline.GeneratedTrackBinders");
        Assert.NotNull(t);
        var m = t!.GetMethod("Register",
            System.Reflection.BindingFlags.Static |
            System.Reflection.BindingFlags.NonPublic |
            System.Reflection.BindingFlags.Public);
        Assert.NotNull(m);
        m!.Invoke(null, null);
    }
}
