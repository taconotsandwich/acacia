using Acacia.Engine.CompilerServices;
using Acacia.Engine.Input;
using Xunit;

namespace Acacia.Engine.Tests;

public class InputDispatcherPlayExitTests
{
    [Fact]
    public void InputResetDropsCallbacksWithoutDispatchingThem()
    {
        int hits = 0;
        void Count(in InputActionContext<bool> context) => hits++;
        new InputAction<bool>(Input.Input.PrimaryUser, 1, "Gameplay/Jump", InputTypes.Button).Started += Count;

        InputSession.End();
        InputCallbackDispatcher.DrainAndDispatch();

        Assert.Equal(0, hits);
    }

    [Fact]
    public void SchemeResetDropsCallbacksWithoutDispatchingThem()
    {
        int hits = 0;
        SchemeChangedDispatcher.Register(Input.Input.PrimaryUser, (in ControlSchemeChanged _) => hits++);

        InputSession.End();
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
            InputContext menu = Input.Input.PrimaryUser.PushContext(gameplay);
            InputContext hud = Input.Input.PrimaryUser.PushContext(gameplay, priority: 5);

            // reload_managed_play invokes the same managed exit before reattaching scripts.
            Assert.Equal(0, PlayModeRuntime.InvokeExit());

            Assert.False(menu.IsActive);
            Assert.False(hud.IsActive);
            Assert.Equal(StatusCode.InvalidArgument, NativeMethods.acacia_input_pop_context(0, menu.Id));
            Assert.Equal(StatusCode.InvalidArgument, NativeMethods.acacia_input_pop_context(0, hud.Id));
        }
        finally
        {
            Assert.Equal(0, PlayModeRuntime.InvokeBeginGeneration());
        }
    }
}
