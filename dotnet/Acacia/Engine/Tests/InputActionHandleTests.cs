using System.Text;
using Acacia.SourceGenerator;
using Xunit;

namespace Acacia.Engine.Tests;

/// Handles read by user and action id. The test world has no action maps, so
/// a handle that looked its path up would find nothing.
public sealed class InputActionHandleTests
{
    private static readonly ulong JumpId = XxHash64.Hash(Encoding.UTF8.GetBytes("Gameplay/Jump"));

    private static InputAction<bool> Jump(InputUser user) =>
        new(user, JumpId, "Gameplay/Jump", InputTypes.Button);

    [Fact]
    public void ActionHandleReadsWithoutResolvingAName()
    {
        if (!NativeInputWorld.IsAvailable)
            return;
        using NativeInputWorld world = NativeInputWorld.Install();
        InputAction<bool> jump = Jump(Input.PrimaryUser);
        int starts = 0;
        using IDisposable subscription = jump.OnStarted(_ => starts++);
        try
        {
            world.InjectButton(Input.PrimaryUser.Index, JumpId, ActionPhase.Started);
            InputCallbackDispatcher.DrainAndDispatch();

            Assert.True(jump.IsValid);
            Assert.True(jump.IsActuated);
            Assert.Equal(1, starts);
        }
        finally
        {
            InputCallbackDispatcher.ResetForPlayExit();
        }
    }

    [Fact]
    public void SecondUserHandleReadsItsOwnState()
    {
        if (!NativeInputWorld.IsAvailable || !NativeFfiFixture.IsAvailable("input-users", "acacia_input_add_user"))
            return;
        using NativeInputWorld world = NativeInputWorld.Install();
        int index = NativeMethods.acacia_input_add_user();
        Assert.Equal(1, index);
        InputAction<bool> primaryJump = Jump(Input.PrimaryUser);
        InputAction<bool> secondJump = Jump(new InputUser(index));
        int primaryStarts = 0;
        int secondStarts = 0;
        using IDisposable primarySubscription = primaryJump.OnStarted(_ => primaryStarts++);
        using IDisposable secondSubscription = secondJump.OnStarted(_ => secondStarts++);
        try
        {
            world.InjectButton(index, JumpId, ActionPhase.Started);
            InputCallbackDispatcher.DrainAndDispatch();

            Assert.True(secondJump.IsValid);
            Assert.True(secondJump.IsActuated);
            Assert.False(primaryJump.IsActuated);
            Assert.Equal(1, secondStarts);
            Assert.Equal(0, primaryStarts);
        }
        finally
        {
            InputCallbackDispatcher.ResetForPlayExit();
        }
    }

    [Fact]
    public void DefaultHandleThrowsInsteadOfReadingAnyUser()
    {
        InputAction<bool> handle = default;

        Assert.False(handle.IsValid);
        Assert.False(handle.User.IsValid);
        Assert.Throws<InvalidOperationException>(() => handle.IsActuated);
        Assert.Throws<InvalidOperationException>(() => handle.OnStarted(_ => { }));
    }
}
