using Acacia.Engine.CompilerServices;
using Acacia.Engine.Input;
using Xunit;

namespace Acacia.Engine.Tests;

public class InputCallbackDispatcherTests
{
    // The primary user's slot and an arbitrary action id; the test world
    // has no action maps, and a Button event needs none.
    private const int PrimaryUser = 0;
    private const ulong JumpActionId = 1;

    [Fact]
    public void SteadyStateDispatchAllocatesNothing()
    {
        if (!NativeInputWorld.IsAvailable)
            return;
        using NativeInputWorld world = NativeInputWorld.Install();
        int calls = 0;
        void Count(in InputActionContext<bool> context) => calls++;
        InputAction<bool> jump = new(Input.Input.PrimaryUser, JumpActionId, "Gameplay/Jump", InputTypes.Button);
        jump.Started += Count;
        jump.Started += Count;
        try
        {
            // Warm up native imports, the pools and the JIT with real frames.
            for (int i = 0; i < 8; i++)
            {
                world.InjectButton(PrimaryUser, JumpActionId, ActionPhase.Started);
                InputCallbackDispatcher.DrainAndDispatch();
            }
            calls = 0;

            long before = GC.GetAllocatedBytesForCurrentThread();
            for (int i = 0; i < 100; i++)
            {
                world.InjectButton(PrimaryUser, JumpActionId, ActionPhase.Started);
                InputCallbackDispatcher.DrainAndDispatch();
            }
            long allocated = GC.GetAllocatedBytesForCurrentThread() - before;

            // Each press frame raises Started once per handler; its Actuated
            // record finds no Actuated handler.
            Assert.Equal(200, calls);
            Assert.Equal(0, allocated);
        }
        finally
        {
            InputSession.End();
        }
    }
}
