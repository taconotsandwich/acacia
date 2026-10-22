using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Scheme changes drain from the frame after they happen, and only while managed
/// services run, so each test opens the service gate and advances the frame.
/// </summary>
public sealed class SchemeChangedDispatcherTests : IDisposable
{
    public SchemeChangedDispatcherTests()
    {
        ManagedServiceStartGate.BeginGeneration(static () => true, static () => { });
    }

    public void Dispose()
    {
        SchemeChangedDispatcher.ResetForPlayExit();
        ManagedServiceStartGate.ResetForTests();
    }

    private static NativeInputWorld InstallWorld(params string[] schemes)
    {
        NativeInputWorld world = NativeInputWorld.Install();
        foreach (string scheme in schemes)
            world.DeclareScheme(scheme);
        return world;
    }

    private static void DrainNextFrame(NativeInputWorld world)
    {
        world.AdvanceFrame();
        SchemeChangedDispatcher.DrainAndDispatch();
    }

    [Fact]
    public void TwoSchemeChangesInOneFrameAreBothDelivered()
    {
        if (!NativeInputWorld.IsAvailable)
            return;
        using NativeInputWorld world = InstallWorld("gamepad", "touch");
        var delivered = new List<string>();
        SchemeChangedDispatcher.Register(change => delivered.Add(change.Current.Name));

        Input.SetScheme(ControlScheme.FromName("gamepad"));
        Input.SetScheme(ControlScheme.FromName("touch"));

        DrainNextFrame(world);
        DrainNextFrame(world);

        Assert.Equal(new[] { "gamepad", "touch" }, delivered);
    }

    [Fact]
    public void LongSchemeNamesAreNotTruncated()
    {
        if (!NativeInputWorld.IsAvailable)
            return;
        string longName = "scheme_" + new string('界', 200);
        using NativeInputWorld world = InstallWorld(longName);
        string? delivered = null;
        SchemeChangedDispatcher.Register(change => delivered = change.Current.Name);

        Input.SetScheme(ControlScheme.FromName(longName));

        DrainNextFrame(world);

        Assert.Equal(longName, delivered);
    }

    [Fact]
    public void UnsubscribingInsideAHandlerDoesNotThrow()
    {
        if (!NativeInputWorld.IsAvailable)
            return;
        using NativeInputWorld world = InstallWorld("gamepad", "touch");
        int selfRemovingCalls = 0;
        int otherCalls = 0;
        Action<ControlSchemeChanged>? selfRemoving = null;
        selfRemoving = _ =>
        {
            selfRemovingCalls++;
            SchemeChangedDispatcher.Unregister(selfRemoving!);
        };
        SchemeChangedDispatcher.Register(selfRemoving);
        SchemeChangedDispatcher.Register(_ => otherCalls++);

        Input.SetScheme(ControlScheme.FromName("gamepad"));
        DrainNextFrame(world);
        Input.SetScheme(ControlScheme.FromName("touch"));
        DrainNextFrame(world);

        Assert.Equal(1, selfRemovingCalls);
        Assert.Equal(2, otherCalls);
    }

    [Fact]
    public void UnsubscribeAppliesToTheNextChangeInTheSameDrain()
    {
        if (!NativeInputWorld.IsAvailable)
            return;
        using NativeInputWorld world = InstallWorld("gamepad", "touch");
        int selfRemovingCalls = 0;
        var delivered = new List<string>();
        Action<ControlSchemeChanged>? selfRemoving = null;
        selfRemoving = _ =>
        {
            selfRemovingCalls++;
            SchemeChangedDispatcher.Unregister(selfRemoving!);
        };
        SchemeChangedDispatcher.Register(selfRemoving);
        SchemeChangedDispatcher.Register(change => delivered.Add(change.Current.Name));

        Input.SetScheme(ControlScheme.FromName("gamepad"));
        Input.SetScheme(ControlScheme.FromName("touch"));

        DrainNextFrame(world);

        Assert.Equal(1, selfRemovingCalls);
        Assert.Equal(new[] { "gamepad", "touch" }, delivered);
    }

    [Fact]
    public void ChangesWithoutSubscribersAreNotReplayed()
    {
        if (!NativeInputWorld.IsAvailable)
            return;
        using NativeInputWorld world = InstallWorld("gamepad");
        SchemeChangedDispatcher.ResetForPlayExit();
        Input.SetScheme(ControlScheme.FromName("gamepad"));
        DrainNextFrame(world);
        int calls = 0;
        SchemeChangedDispatcher.Register(_ => calls++);

        DrainNextFrame(world);

        Assert.Equal(0, calls);
    }
}
