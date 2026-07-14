using Xunit;

namespace Acacia.Engine.Tests;

public class InputDispatcherPlayExitTests
{
    [Fact]
    public void InputResetDropsCallbacksWithoutDispatchingThem()
    {
        int hits = 0;
        InputCallbackDispatcher.Register(1, (_, _) => hits++);

        InputCallbackDispatcher.ResetForPlayExit();
        InputCallbackDispatcher.DrainAndDispatch();

        Assert.Equal(0, hits);
    }

    [Fact]
    public void SchemeResetDropsCallbacksWithoutDispatchingThem()
    {
        int hits = 0;
        SchemeChangedDispatcher.Register(_ => hits++);

        SchemeChangedDispatcher.ResetForPlayExit();
        SchemeChangedDispatcher.DrainAndDispatch();

        Assert.Equal(0, hits);
    }

    [Fact]
    public void InputResetDropsWorldScopedActionIds()
    {
        Input.CacheActionForTests(
            "Gameplay/Jump",
            77,
            InputValueKind.Button,
            0,
            0);

        Assert.Equal(1, Input.CachedActionCountForTests);
        Input.ResetForPlayExit();

        Assert.Equal(0, Input.CachedActionCountForTests);
    }
}
