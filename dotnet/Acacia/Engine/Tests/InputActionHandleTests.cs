using System.Text;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Input;
using Acacia.SourceGenerator;
using Xunit;

namespace Acacia.Engine.Tests;

/// Handles read by user and action id. The test world has no action maps, so
/// a handle that looked its path up would find nothing.
public sealed class InputActionHandleTests
{
    private static readonly ulong JumpId = XxHash64.Hash(Encoding.UTF8.GetBytes("Gameplay/Jump"));

    private static InputAction<bool> Jump(InputUser user) => new(user, JumpId, "Gameplay/Jump", InputTypes.Button);

    [Fact]
    public void ActionHandleReadsWithoutResolvingAName()
    {
        if (!NativeInputWorld.IsAvailable)
            return;
        using NativeInputWorld world = NativeInputWorld.Install();
        InputAction<bool> jump = Jump(Input.Input.PrimaryUser);
        int starts = 0;
        void Count(in InputActionContext<bool> context) => starts++;
        jump.Started += Count;
        try
        {
            world.InjectButton(Input.Input.PrimaryUser.Index, JumpId, ActionPhase.Started);
            InputCallbackDispatcher.DrainAndDispatch();

            Assert.True(jump.IsValid);
            Assert.True(jump.IsActuated);
            Assert.Equal(1, starts);
        }
        finally
        {
            InputSession.End();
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
        InputAction<bool> primaryJump = Jump(Input.Input.PrimaryUser);
        InputAction<bool> secondJump = Jump(new InputUser(index));
        int primaryStarts = 0;
        int secondStarts = 0;
        void CountPrimary(in InputActionContext<bool> context) => primaryStarts++;
        void CountSecond(in InputActionContext<bool> context) => secondStarts++;
        primaryJump.Started += CountPrimary;
        secondJump.Started += CountSecond;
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
            InputSession.End();
        }
    }

    [Fact]
    public void DefaultHandleThrowsInsteadOfReadingAnyUser()
    {
        InputAction<bool> handle = default;

        Assert.False(handle.IsValid);
        Assert.False(handle.User.IsValid);
        Assert.Throws<InvalidOperationException>(() => handle.IsActuated);
        void Ignore(in InputActionContext<bool> context) { }
        Assert.Throws<InvalidOperationException>(() => handle.Started += Ignore);
    }
}
