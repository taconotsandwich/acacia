using Acacia.Engine.Input;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class InputSchemeBatchTests
{
    [Fact]
    public void SchemeNoneMatchesDefaultAndEmptyNativeNames()
    {
        Assert.Equal(ControlScheme.None, default(ControlScheme));
        Assert.Equal(ControlScheme.None, ControlScheme.FromName(string.Empty));
        Assert.Equal(0UL, ControlScheme.None.Id);
        Assert.Equal(string.Empty, ControlScheme.None.Name);
    }

    [Fact]
    public void UnsubscribingDuringAnOrderedBatchIsSafe()
    {
        InputSession.End();
        var calls = new List<string>();
        InputSchemeChangedHandler first = null!;
        first = (in ControlSchemeChanged change) =>
        {
            calls.Add("first:" + change.Current.Name);
            SchemeChangedDispatcher.Unregister(Input.Input.PrimaryUser, first);
        };
        InputSchemeChangedHandler second = (in ControlSchemeChanged change) =>
            calls.Add("second:" + change.Current.Name);
        SchemeChangedDispatcher.Register(Input.Input.PrimaryUser, first);
        SchemeChangedDispatcher.Register(Input.Input.PrimaryUser, second);
        try
        {
            SchemeChangedDispatcher.DispatchBatch(
                new[]
                {
                    new ControlSchemeChanged(
                        Input.Input.PrimaryUser,
                        ControlScheme.None,
                        ControlScheme.FromName("KeyboardMouse"),
                        Frame: 1
                    ),
                    new ControlSchemeChanged(
                        Input.Input.PrimaryUser,
                        ControlScheme.FromName("KeyboardMouse"),
                        ControlScheme.FromName("Gamepad"),
                        Frame: 2
                    ),
                }
            );
            Assert.Equal(new[] { "first:KeyboardMouse", "second:KeyboardMouse", "second:Gamepad" }, calls);
        }
        finally
        {
            InputSession.End();
        }
    }
}
