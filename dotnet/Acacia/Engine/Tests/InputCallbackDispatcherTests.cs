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
        InputCallbackDispatcher.Register(PrimaryUser, JumpActionId, (_, _) => calls++);
        InputCallbackDispatcher.Register(PrimaryUser, JumpActionId, (_, _) => calls++);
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

            // Each press frame drains a Started and an Actuated record.
            Assert.Equal(400, calls);
            Assert.Equal(0, allocated);
        }
        finally
        {
            InputCallbackDispatcher.ResetForPlayExit();
        }
    }
}
