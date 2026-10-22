using Xunit;

namespace Acacia.Engine.Tests;

public class InputDispatcherPlayExitTests
{
    [Fact]
    public void InputResetDropsCallbacksWithoutDispatchingThem()
    {
        int hits = 0;
        void Count(in InputActionContext<bool> context) => hits++;
        new InputAction<bool>(Input.PrimaryUser, 1, "Gameplay/Jump", InputTypes.Button).Started += Count;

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
    public void ReloadPopsContextsPushedByScripts()
    {
        if (!NativeInputWorld.IsAvailable)
            return;
        using NativeInputWorld world = NativeInputWorld.Install();
        try
        {
            var gameplay = new InputActionMap(1, "Gameplay");
            using InputContext menu = Input.PushContext(new InputContextOptions { Name = "Menu", Map = gameplay });
            using InputContext hud = Input.PushContext(new InputContextOptions { Name = "Hud", Priority = 5, Map = gameplay });

            // reload_managed_play invokes the same managed exit before reattaching scripts.
            Assert.Equal(0, PlayModeRuntime.InvokeExit());

            Assert.False(menu.IsValid);
            Assert.False(hud.IsValid);
            Assert.Equal(StatusCode.InvalidArgument, NativeMethods.acacia_input_pop_context(0, menu.Id));
            Assert.Equal(StatusCode.InvalidArgument, NativeMethods.acacia_input_pop_context(0, hud.Id));
        }
        finally
        {
            Assert.Equal(0, PlayModeRuntime.InvokeBeginGeneration());
        }
    }
}
