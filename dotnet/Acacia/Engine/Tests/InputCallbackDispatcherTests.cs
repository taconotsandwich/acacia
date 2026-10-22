using Xunit;

namespace Acacia.Engine.Tests;

public class InputCallbackDispatcherTests
{
    // The first action's FFI id; the test world has no action maps, and a
    // Button event needs none.
    private const ulong JumpActionId = 1;

    [Fact]
    public void SteadyStateDispatchAllocatesNothing()
    {
        if (!NativeInputWorld.IsAvailable)
            return;
        using NativeInputWorld world = NativeInputWorld.Install();
        int calls = 0;
        InputCallbackDispatcher.Register(JumpActionId, (_, _) => calls++);
        InputCallbackDispatcher.Register(JumpActionId, (_, _) => calls++);
        try
        {
            // Warm up native imports, the pools and the JIT with real frames.
            for (int i = 0; i < 8; i++)
            {
                world.InjectButton(JumpActionId, ActionPhase.Started);
                InputCallbackDispatcher.DrainAndDispatch();
            }
            calls = 0;

            long before = GC.GetAllocatedBytesForCurrentThread();
            for (int i = 0; i < 100; i++)
            {
                world.InjectButton(JumpActionId, ActionPhase.Started);
                InputCallbackDispatcher.DrainAndDispatch();
            }
            long allocated = GC.GetAllocatedBytesForCurrentThread() - before;

            Assert.Equal(200, calls);
            Assert.Equal(0, allocated);
        }
        finally
        {
            InputCallbackDispatcher.ResetForPlayExit();
        }
    }
}
