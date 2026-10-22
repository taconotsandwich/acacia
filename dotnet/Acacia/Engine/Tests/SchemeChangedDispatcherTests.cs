using Xunit;

namespace Acacia.Engine.Tests;

public class SchemeChangedDispatcherTests
{
    [Fact]
    public void TwoSchemeChangesInOneFrameAreBothDelivered()
    {
        if (!NativeInputWorld.IsAvailable)
            return;
        using NativeInputWorld world = NativeInputWorld.Install();
        var delivered = new List<string>();
        Action<ControlSchemeChanged> handler = change => delivered.Add(change.Scheme.Name);
        SchemeChangedDispatcher.Register(handler);
        try
        {
            Input.SetScheme(new ControlScheme("gamepad"));
            Input.SetScheme(new ControlScheme("touch"));

            SchemeChangedDispatcher.DrainAndDispatch();
            SchemeChangedDispatcher.DrainAndDispatch();

            Assert.Equal(new[] { "gamepad", "touch" }, delivered);
        }
        finally
        {
            SchemeChangedDispatcher.ResetForPlayExit();
        }
    }

    [Fact]
    public void LongSchemeNamesAreNotTruncated()
    {
        if (!NativeInputWorld.IsAvailable)
            return;
        using NativeInputWorld world = NativeInputWorld.Install();
        string longName = "scheme_" + new string('界', 200);
        string? delivered = null;
        SchemeChangedDispatcher.Register(change => delivered = change.Scheme.Name);
        try
        {
            Input.SetScheme(new ControlScheme(longName));

            SchemeChangedDispatcher.DrainAndDispatch();

            Assert.Equal(longName, delivered);
        }
        finally
        {
            SchemeChangedDispatcher.ResetForPlayExit();
        }
    }

    [Fact]
    public void UnsubscribingInsideAHandlerDoesNotThrow()
    {
        if (!NativeInputWorld.IsAvailable)
            return;
        using NativeInputWorld world = NativeInputWorld.Install();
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
        try
        {
            Input.SetScheme(new ControlScheme("gamepad"));
            SchemeChangedDispatcher.DrainAndDispatch();
            Input.SetScheme(new ControlScheme("touch"));
            SchemeChangedDispatcher.DrainAndDispatch();

            Assert.Equal(1, selfRemovingCalls);
            Assert.Equal(2, otherCalls);
        }
        finally
        {
            SchemeChangedDispatcher.ResetForPlayExit();
        }
    }

    [Fact]
    public void UnsubscribeAppliesToTheNextChangeInTheSameDrain()
    {
        if (!NativeInputWorld.IsAvailable)
            return;
        using NativeInputWorld world = NativeInputWorld.Install();
        int selfRemovingCalls = 0;
        var delivered = new List<string>();
        Action<ControlSchemeChanged>? selfRemoving = null;
        selfRemoving = _ =>
        {
            selfRemovingCalls++;
            SchemeChangedDispatcher.Unregister(selfRemoving!);
        };
        SchemeChangedDispatcher.Register(selfRemoving);
        SchemeChangedDispatcher.Register(change => delivered.Add(change.Scheme.Name));
        try
        {
            Input.SetScheme(new ControlScheme("gamepad"));
            Input.SetScheme(new ControlScheme("touch"));

            SchemeChangedDispatcher.DrainAndDispatch();

            Assert.Equal(1, selfRemovingCalls);
            Assert.Equal(new[] { "gamepad", "touch" }, delivered);
        }
        finally
        {
            SchemeChangedDispatcher.ResetForPlayExit();
        }
    }

    [Fact]
    public void ChangesWithoutSubscribersAreNotReplayed()
    {
        if (!NativeInputWorld.IsAvailable)
            return;
        using NativeInputWorld world = NativeInputWorld.Install();
        SchemeChangedDispatcher.ResetForPlayExit();
        Input.SetScheme(new ControlScheme("gamepad"));
        SchemeChangedDispatcher.DrainAndDispatch();
        int calls = 0;
        SchemeChangedDispatcher.Register(_ => calls++);
        try
        {
            SchemeChangedDispatcher.DrainAndDispatch();

            Assert.Equal(0, calls);
        }
        finally
        {
            SchemeChangedDispatcher.ResetForPlayExit();
        }
    }
}
