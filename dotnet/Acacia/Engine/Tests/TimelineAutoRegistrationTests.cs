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
                $"{id} should be registered after GeneratedTrackBinders.Register()"
            );
        }
    }

    [Fact]
    public void Register_FactoriesProduceFreshInstancesPerLookup()
    {
        TimelineRegistry.Reset();
        InvokeGeneratedRegister();

        var first = TimelineRegistry.TryCreate(BuiltinTrackTypeId.Transform3DPosition.AsHandle(), out var a);
        var second = TimelineRegistry.TryCreate(BuiltinTrackTypeId.Transform3DPosition.AsHandle(), out var b);
        Assert.True(first);
        Assert.True(second);
        Assert.NotNull(a);
        Assert.NotNull(b);
        Assert.NotSame(a, b);
    }

    [Fact]
    public void PlayExitResetKeepsNonCollectibleRegistrationsAndRestoresBuiltins()
    {
        var customId = new TrackTypeId(60_101);
        const string customName = "PlayExitCustom";
        TimelineRegistry.Reset();

        // The engine and this test assembly never unload, so their registrations outlive play mode.
        TimelineRegistry.RegisterTrack<TimelineClip, MethodCallBinder>(
            customName,
            customId,
            static (id, start, duration, _, _) => new TimelineClip(id, start, duration)
        );

        TimelineRegistry.ResetForPlayExit();

        Assert.True(TimelineRegistry.IsRegistered(customId));
        Assert.True(TimelineRegistry.TryResolveTrackType(customName, out TrackTypeId resolved));
        Assert.Equal(customId, resolved);
        Assert.True(TimelineClipBuilderRegistry.IsRegistered(customName));
        foreach (BuiltinTrackTypeId id in Enum.GetValues<BuiltinTrackTypeId>())
            Assert.True(TimelineRegistry.IsRegistered(id.AsHandle()));
    }

    [Fact]
    public void A_custom_type_name_is_refused_only_when_it_is_a_built_in_member_name()
    {
        var customId = new TrackTypeId(60_002);
        Assert.Throws<ArgumentException>(() =>
            TimelineRegistry.Register("Transform3DPosition", customId, static () => new MethodCallBinder())
        );
        Assert.Throws<ArgumentException>(() =>
            TimelineRegistry.RegisterMarker("Signal", new MarkerTypeId(60_002), static () => new NoMarkerHandler())
        );
        try
        {
            TimelineRegistry.Register("7", customId, static () => new MethodCallBinder());
            TimelineRegistry.RegisterMarker("1", new MarkerTypeId(60_002), static () => new NoMarkerHandler());

            Assert.True(TimelineRegistry.TryResolveTrackType("7", out var track));
            Assert.Equal(customId, track);
            Assert.True(TimelineRegistry.TryResolveMarkerType("1", out var marker));
            Assert.Equal(new MarkerTypeId(60_002), marker);
        }
        finally
        {
            TimelineRegistry.ResetForPlayExit();
        }
    }

    /// <summary>
    /// Invoke the generated <c>GeneratedTrackBinders.Register</c> method via reflection so this
    /// test does not need <c>internal</c> visibility into the generated class.
    /// </summary>
    private static void InvokeGeneratedRegister()
    {
        var t = typeof(BuiltinTrackTypeId).Assembly.GetType("Acacia.Engine.Timeline.GeneratedTrackBinders");
        Assert.NotNull(t);
        var m = t!.GetMethod(
            "Register",
            System.Reflection.BindingFlags.Static
                | System.Reflection.BindingFlags.NonPublic
                | System.Reflection.BindingFlags.Public
        );
        Assert.NotNull(m);
        m!.Invoke(null, null);
    }

    private sealed class NoMarkerHandler : ITimelineMarkerHandler
    {
        public void OnMarker(TimelineMarkerEvent marker) { }
    }
}
